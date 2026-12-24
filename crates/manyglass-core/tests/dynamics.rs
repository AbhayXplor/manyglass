//! End-to-end checks for the social pull using a fixed test model.

use manyglass_core::engine::social_pull;
use manyglass_core::{simulate, CompletionRequest, CompletionResponse, Model, Result, Scenario};

/// Author-shaped model: the author always posts, everyone else always likes
/// post #1 with a zero model delta. Any stance change in the reader must come
/// from the social pull alone.
struct LikeAuthorModel;

impl Model for LikeAuthorModel {
    fn name(&self) -> &str {
        "like-author-test"
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let is_author = request.prompt.contains("YOU: Author");
        let text = if is_author {
            r#"{"action":"post","target":null,"delta":0,"why":"stating view","text":"This is where I stand."}"#
        } else {
            r#"{"action":"like","target":1,"delta":0,"why":"agree","text":""}"#
        };
        Ok(CompletionResponse {
            text: text.to_string(),
        })
    }
}

fn scenario(reader_stance: f32, author_stance: f32, author_influence: f32) -> Scenario {
    serde_json::from_str(&format!(
        r#"{{
          "title": "Pull test",
          "seed_text": "A tiny test.",
          "question": "Which way?",
          "options": ["Low", "High"],
          "rounds": 4,
          "agents": [
            {{ "name": "Author", "group": "g", "stance": {author_stance}, "influence": {author_influence}, "activity": 1.0 }},
            {{ "name": "Reader", "group": "g", "stance": {reader_stance}, "influence": 20, "activity": 1.0 }}
          ]
        }}"#
    ))
    .unwrap()
}

#[test]
fn liking_a_post_pulls_the_reader_toward_the_author() {
    let scenario = scenario(40.0, 70.0, 90.0);
    let result = simulate(&scenario, 1, Some(4), &LikeAuthorModel).unwrap();

    let reader = result.agents.iter().find(|a| a.name == "Reader").unwrap();
    let author = result.agents.iter().find(|a| a.name == "Author").unwrap();
    assert!(
        reader.stance_end > 40.0 + 0.5,
        "reader moved toward the author: {}",
        reader.stance_end
    );
    assert!(
        reader.stance_end < 70.0,
        "reader does not jump to the author view in four rounds: {}",
        reader.stance_end
    );
    assert_eq!(
        author.stance_end, 70.0,
        "the author's own post does not move them"
    );

    // Every applied delta on the reader is positive and equals the recorded value.
    for action in result.actions.iter().filter(|a| a.kind == "like") {
        assert!(action.delta > 0.0, "like pulls up: {:?}", action);
    }
}

#[test]
fn distant_views_barely_pull() {
    let near = simulate(&scenario(40.0, 70.0, 90.0), 1, Some(4), &LikeAuthorModel).unwrap();
    let far = simulate(&scenario(5.0, 95.0, 90.0), 1, Some(4), &LikeAuthorModel).unwrap();

    let near_move = near
        .agents
        .iter()
        .find(|a| a.name == "Reader")
        .unwrap()
        .stance_end
        - 40.0;
    let far_move = far
        .agents
        .iter()
        .find(|a| a.name == "Reader")
        .unwrap()
        .stance_end
        - 5.0;
    assert!(near_move > far_move, "near {near_move} vs far {far_move}");
    assert!(
        far_move < 0.6 && far_move * 5.0 < near_move,
        "a 90 point gap gives little pull: far {far_move}, near {near_move}"
    );
}

#[test]
fn like_without_target_reacts_to_newest_feed_post() {
    // Small models often answer `like` with `target: null`. The engine should
    // engage with the newest feed item instead of dropping the turn.
    struct TargetlessLikeModel;
    impl Model for TargetlessLikeModel {
        fn name(&self) -> &str {
            "targetless-test"
        }
        fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
            let text = if request.prompt.contains("YOU: Author") {
                r#"{"action":"post","target":null,"delta":0,"why":"stating view","text":"This is where I stand."}"#
            } else {
                r#"{"action":"like","target":null,"delta":0,"why":"agree","text":""}"#
            };
            Ok(CompletionResponse {
                text: text.to_string(),
            })
        }
    }

    let result = simulate(
        &scenario(40.0, 70.0, 90.0),
        1,
        Some(4),
        &TargetlessLikeModel,
    )
    .unwrap();
    let likes = result.actions.iter().filter(|a| a.kind == "like").count();
    assert!(
        likes > 0,
        "target-less likes engage with the feed: {:?}",
        result.actions
    );
    let reader = result.agents.iter().find(|a| a.name == "Reader").unwrap();
    assert!(
        reader.stance_end > 40.2,
        "reader still gets the social pull: {}",
        reader.stance_end
    );
}

#[test]
fn runs_stay_deterministic_with_the_new_rules() {
    let scenario = scenario(40.0, 70.0, 90.0);
    let first = simulate(&scenario, 11, Some(4), &LikeAuthorModel).unwrap();
    let second = simulate(&scenario, 11, Some(4), &LikeAuthorModel).unwrap();
    assert_eq!(
        serde_json::to_string(&first).unwrap(),
        serde_json::to_string(&second).unwrap()
    );
}

#[test]
fn missing_targets_still_become_ignore_without_pull() {
    struct BadTargetModel;
    impl Model for BadTargetModel {
        fn name(&self) -> &str {
            "bad-target-test"
        }
        fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
            Ok(CompletionResponse {
                text: r#"{"action":"like","target":999,"delta":10,"why":"x","text":""}"#.into(),
            })
        }
    }
    let scenario = scenario(40.0, 70.0, 90.0);
    let result = simulate(&scenario, 3, Some(2), &BadTargetModel).unwrap();
    assert!(result
        .actions
        .iter()
        .all(|a| a.kind == "ignore" && a.delta == 0.0));
    assert!(
        (result.final_mean_stance - 55.0).abs() < 0.001,
        "nobody moves"
    );
}

#[test]
fn empty_feed_target_action_with_text_becomes_a_post() {
    struct LikesOnEmptyFeed;
    impl Model for LikesOnEmptyFeed {
        fn name(&self) -> &str {
            "empty-feed-test"
        }
        fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
            Ok(CompletionResponse {
                text: r#"{"action":"like","target":null,"delta":2,"why":"nothing here yet","text":"Let us start the discussion."}"#.into(),
            })
        }
    }

    let scenario: Scenario = serde_json::from_str(
        r#"{
          "title": "Empty feed test",
          "seed_text": "Tiny test.",
          "question": "Which way?",
          "options": ["Low", "High"],
          "rounds": 1,
          "agents": [
            { "name": "A", "stance": 50, "activity": 1.0 },
            { "name": "B", "stance": 50, "activity": 1.0 }
          ]
        }"#,
    )
    .unwrap();
    let result = simulate(&scenario, 1, Some(1), &LikesOnEmptyFeed).unwrap();
    assert_eq!(result.posts.len(), 1, "first agent starts the discussion");
    assert_eq!(
        result.actions.iter().filter(|a| a.kind == "post").count(),
        1
    );
    assert_eq!(
        result.actions.iter().filter(|a| a.kind == "like").count(),
        1,
        "second agent now has a feed and likes that post"
    );
    assert!(result.actions.iter().all(|a| a.kind != "ignore"));
    assert_eq!(result.posts[0].text, "Let us start the discussion.");
}

#[test]
fn template_echo_never_becomes_post_content() {
    struct EchoesTemplate;
    impl Model for EchoesTemplate {
        fn name(&self) -> &str {
            "template-echo-test"
        }
        fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
            Ok(CompletionResponse {
                text: r#"{"action":"like","target":null,"delta":0,"why":"max 12 words","text":"max 15 words"}"#.into(),
            })
        }
    }

    let scenario: Scenario = serde_json::from_str(
        r#"{
          "title": "Echo test",
          "seed_text": "Tiny test.",
          "question": "Which way?",
          "options": ["Low", "High"],
          "rounds": 2,
          "agents": [
            { "name": "A", "stance": 50, "activity": 1.0 },
            { "name": "B", "stance": 50, "activity": 1.0 }
          ]
        }"#,
    )
    .unwrap();
    let result = simulate(&scenario, 1, Some(2), &EchoesTemplate).unwrap();
    assert!(result.posts.is_empty(), "placeholder text is not a post");
    assert!(result.actions.iter().all(|a| a.kind == "ignore"));
}

#[test]
fn short_reason_and_short_message_are_template_echoes() {
    struct EchoesWords;
    impl Model for EchoesWords {
        fn name(&self) -> &str {
            "word-echo-test"
        }
        fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
            Ok(CompletionResponse {
                text: r#"{"action":"post","target":null,"delta":3,"why":"a short reason","text":"a short message"}"#.into(),
            })
        }
    }

    let scenario: Scenario = serde_json::from_str(
        r#"{
          "title": "Word echo test",
          "seed_text": "Tiny test.",
          "question": "Which way?",
          "options": ["Low", "High"],
          "rounds": 1,
          "agents": [
            { "name": "A", "stance": 50, "activity": 1.0 },
            { "name": "B", "stance": 50, "activity": 1.0 }
          ]
        }"#,
    )
    .unwrap();
    let result = simulate(&scenario, 1, Some(1), &EchoesWords).unwrap();
    assert!(
        result.posts.iter().all(|p| p.text == "(no text)"),
        "echoed placeholder words are replaced: {:?}",
        result.posts
    );
}

#[test]
fn model_deltas_are_damped() {
    struct PostsMax;
    impl Model for PostsMax {
        fn name(&self) -> &str {
            "max-delta-test"
        }
        fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
            Ok(CompletionResponse {
                text: r#"{"action":"post","target":null,"delta":15,"why":"excited","text":"Big change today."}"#.into(),
            })
        }
    }

    let scenario = scenario(40.0, 70.0, 90.0);
    let result = simulate(&scenario, 1, Some(1), &PostsMax).unwrap();
    assert_eq!(result.actions.len(), 2);
    for action in &result.actions {
        assert!(
            (action.delta - 7.5).abs() < 0.001,
            "a post has no social pull, so the damped model delta is recorded: {action:?}"
        );
    }
    let reader = result.agents.iter().find(|a| a.name == "Reader").unwrap();
    let author = result.agents.iter().find(|a| a.name == "Author").unwrap();
    assert!(
        (reader.stance_end - 47.5).abs() < 0.001,
        "{}",
        reader.stance_end
    );
    assert!(
        (author.stance_end - 77.5).abs() < 0.001,
        "{}",
        author.stance_end
    );
}

#[test]
fn social_pull_rules_hold() {
    let up = social_pull("like", 40.0, 60.0, 80.0);
    let down = social_pull("like", 60.0, 40.0, 80.0);
    assert!(up > 0.0 && down < 0.0, "pulls toward the author");
    assert!((up + down).abs() < 0.0001, "symmetric");

    let reply = social_pull("reply", 40.0, 60.0, 80.0);
    let repost = social_pull("repost", 40.0, 60.0, 80.0);
    assert!(
        (reply - 2.0 * up).abs() < 0.0001,
        "like pulls half as much as reply"
    );
    assert!((repost - reply).abs() < 0.0001);
    assert_eq!(social_pull("post", 40.0, 60.0, 80.0), 0.0);
    assert_eq!(social_pull("ignore", 40.0, 60.0, 80.0), 0.0);
    assert_eq!(social_pull("reply", 40.0, 60.0, 0.0), 0.0);
    assert!(
        social_pull("reply", 40.0, 60.0, 20.0) < reply,
        "influence scales pull"
    );

    let near = social_pull("reply", 45.0, 55.0, 100.0);
    let far = social_pull("reply", 0.0, 100.0, 100.0);
    assert!(near > 0.5, "a 10 point gap still moves: {near}");
    assert!(far.abs() < 0.1, "a 100 point gap barely moves: {far}");
    let max = (0..=100)
        .map(|d| social_pull("repost", 0.0, d as f32, 100.0))
        .fold(0.0_f32, f32::max);
    assert!(max < 15.0, "max pull is {max}");
}
