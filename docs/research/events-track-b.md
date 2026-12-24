# Track B: reaction and backlash benchmark (18 real cases)

Date: 2026-12-24. File: `examples/events-track-b.json`. Issue: #81.

This set tests how a simulated crowd reacts to real product launches, pricing changes and PR crises. It is separate from Track A (factual forecasting). Each case has a binary outcome known from public reporting, a pre-outcome scenario, six personas, a small knowledge map with real entities and relations, and one counterfactual fork.

## Outcome rule

Question for every case: **did the company reverse, cancel or compensate for the change within 90 days of public backlash?**

- Option 1 (view 0): `No, it kept the change`
- Option 2 (view 100): `Yes, it reversed or compensated`
- `base_rates` is `[0.5, 0.5]` for every case. No reliable pre-event market price was found for these reaction questions; 50/50 is an explicit uninformative baseline, not a claimed market quote.
- Sources are stored in each event (`sources`) and listed below. Dates are publication or announcement dates, before the outcome was known.

## Cases (9 yes, 9 no)

| Id | Date | Type | Outcome | What happened |
|---|---|---|---|---|
| `netflix-qwikster-2011` | 2011-09-19 | pricing | Yes | Netflix cancelled the Qwikster DVD split on 2011-10-10, 21 days later. The July price rise stayed. |
| `xbox-one-drm-2013` | 2013-06-12 | product launch | Yes | Microsoft reversed the daily online check-in and used-game limits on 2013-06-19, 7 days later. |
| `battlefront2-lootboxes-2017` | 2017-11-15 | product launch | Yes | EA turned off microtransactions hours before launch on 2017-11-16/17. |
| `fallout76-canvas-bag-2018` | 2018-11-28 | PR crisis | Yes | After first offering 500 Atoms, Bethesda said on 2018-12-03 it would make replacement canvas bags. |
| `apple-batterygate-2017` | 2017-12-21 | PR crisis | Yes | Apple apologized and cut battery replacement to $29 on 2017-12-28. |
| `rtx4080-unlaunch-2022` | 2022-09-20 | product launch | Yes | Nvidia "unlaunched" the confusing RTX 4080 12GB on 2022-10-14. |
| `dnd-ogl-2023` | 2023-01-06 | PR crisis | Yes | Wizards left OGL 1.0a untouched and put SRD 5.1 under Creative Commons on 2023-01-27. |
| `unity-runtime-fee-2023` | 2023-09-13 | pricing | Yes | Unity rolled back key parts of the Runtime Fee on 2023-09-22 after developer backlash. |
| `helldivers2-psn-2024` | 2024-05-04 | PR crisis | Yes | Sony dropped mandatory PSN linking for Steam players on 2024-05-06. |
| `netflix-password-sharing-2023` | 2023-05-24 | pricing | No | Netflix kept paid sharing; Q2 2023 paid net additions were 5.9M and US sign-ups jumped. |
| `whatsapp-privacy-2021` | 2021-01-06 | PR crisis | No | WhatsApp delayed the deadline to 2021-05-15 but kept the policy. |
| `spotify-rogan-2022` | 2022-01-31 | PR crisis | No | Spotify added a COVID content advisory but kept the Joe Rogan deal and show. |
| `reddit-api-2023` | 2023-04-19 | pricing | No | Reddit kept the API pricing after the June 2023 subreddit blackout. |
| `psplus-price-2023` | 2023-08-30 | pricing | No | Sony kept the 12-month PlayStation Plus price rise. |
| `xbox-gamepass-price-2024` | 2024-07-09 | pricing | No | Microsoft kept the Game Pass price rises and new Standard tier. |
| `nintendo-expansion-pass-2021` | 2021-10-15 | pricing | No | Nintendo kept the $49.99 Expansion Pack price and launched it on 2021-10-25. |
| `diablo-immortal-2018` | 2018-11-02 | product launch | No | Blizzard kept the mobile plan; Diablo Immortal launched on 2022-06-02. |
| `nintendo-switch2-price-2025` | 2025-04-02 | pricing | No | Nintendo confirmed on 2025-04-18 that the $449.99 console and $79.99 Mario Kart price would not change. |

Type mix: 8 pricing, 6 PR crisis, 4 product launch. Outcome mix: 9 yes, 9 no.

## Sources

- **Netflix Qwikster**: Reuters, "Netflix CEO Hastings ends Qwikster before it starts" (2011-10-10), https://www.reuters.com/article/business/netflix-ceo-hastings-ends-qwikster-before-it-starts-idUSTRE7992EB ; NPR, "Netflix Scuttles Its 'Qwikster' DVD Rental Plan" (2011-10-10), https://www.npr.org/sections/thetwo-way/2011/10/10/141209082/netflix-kills-qwikster-price-hike-lives-on
- **Xbox One DRM**: WIRED, "Xbox 180: Microsoft Fully Reverses Xbox One's DRM Policies" (2013-06-19), https://www.wired.com/2013/06/xbox-one-drm/ ; CNET, "Microsoft pulls a 180" (2013-06-19), https://www.cnet.com/tech/tech-industry/microsoft-pulls-a-180-reverses-xbox-one-always-on-drm-and-used-games-policy
- **Battlefront II**: WSJ, "Electronic Arts Pulls Microtransactions From 'Star Wars Battlefront II' After Fan Backlash" (2017-11-17), https://www.wsj.com/articles/electronic-arts-pulls-microtransactions-from-star-wars-battlefront-ii-after-fan-backlash-1510936871 ; The Verge, "EA reverses course" (2017-11-16), https://www.theverge.com/2017/11/16/16668234/battlefront-2-loot-boxes-crystal-microtransactions-removed-ea
- **Fallout 76 bag**: Polygon, "Bethesda to replace Fallout 76 Power Armor edition's nylon bags with canvas upgrade" (2018-11-28, updated Dec 3), https://www.polygon.com/2018/11/28/18116518/fallout-76-power-armor-edition-bag-west-tek-bethesda ; PC Gamer, "Bethesda will send proper canvas bags" (2018-12-03), https://www.pcgamer.com/bethesda-will-send-proper-canvas-bags-to-fallout-76-power-armor-edition-owners
- **Apple battery slowdown**: The Verge, "Apple apologizes for iPhone slowdown drama, offers $29 battery replacements" (2017-12-28), https://www.theverge.com/2017/12/28/16827248/apple-iphone-battery-replacement-price-slow-down-apology ; CNBC, full letter (2017-12-28), https://www.cnbc.com/2017/12/28/apple-batterygate-letter-full-text.html
- **RTX 4080 12GB**: NVIDIA, "Unlaunching The 12GB 4080" (2022-10-14), https://www.nvidia.com/en-us/geforce/news/12gb-4080-unlaunch/ ; The Verge, "Nvidia says it's 'unlaunching' the 12GB RTX 4080 after backlash" (2022-10-14), https://www.theverge.com/2022/10/14/23404595/nvidia-rtx-408-12gb-unlaunch
- **D&D OGL**: D&D Beyond, "OGL 1.0a & Creative Commons" (2023-01-27), https://www.dndbeyond.com/posts/1439-ogl-1-0a-creative-commons ; NPR, "Fans said the future of Dungeons & Dragons was at risk" (2023-02-04), https://www.npr.org/2023/02/04/1154247737/fans-said-the-future-of-dungeons-dragons-was-at-risk-so-they-went-to-battle
- **Unity Runtime Fee**: Unity, "An open letter to our community" (2023-09-22), https://unity.com/blog/an-open-letter-to-our-community ; Reuters, "Unity Software rolls back parts of new pricing policy after backlash" (2023-09-22), https://www.reuters.com/technology/unity-software-rolls-back-parts-new-pricing-policy-after-backlash-2023-09-22
- **Helldivers 2 PSN**: Steam announcement with 2024-05-06 update, https://steamcommunity.com/games/553850/announcements/detail/4196868529806518742 ; The Verge, "Sony reverses unpopular Helldivers 2 decision after blistering player reaction" (2024-05-06), https://www.theverge.com/24150327/sony-helldivers-2-review-bombing-psn-login
- **Netflix password sharing**: Reuters, "Netflix expands password sharing crackdown around the world" (2023-05-23), https://www.reuters.com/business/media-telecom/netflix-updates-policy-user-account-sharing-2023-05-23 ; Netflix Q2 2023 shareholder letter via SEC (2023-07-19), https://www.sec.gov/Archives/edgar/data/1065280/000106528023000197/ex991_q223.htm
- **WhatsApp privacy policy**: The Verge, "WhatsApp to delay new privacy policy" (2021-01-15), https://www.theverge.com/2021/1/15/22233257/whatsapp-privacy-policy-update-delayed-three-months ; Reuters, "WhatsApp to move ahead with privacy update despite backlash" (2021-02-19), https://www.reuters.com/technology/whatsapp-move-ahead-with-privacy-update-despite-backlash-2021-02-19
- **Spotify and Joe Rogan**: The New York Times, "Spotify and Joe Rogan Respond to Complaints About Covid Misinformation" (2022-01-30), https://www.nytimes.com/2022/01/30/arts/music/spotify-joe-rogan-ceo.html ; Reuters, "Spotify CEO condemns Rogan over racial slurs, but won't silence him" (2022-02-07), https://www.reuters.com/world/us/spotify-ceo-condemns-rogan-over-racial-slurs-wont-silence-him-2022-02-07
- **Reddit API pricing**: TechCrunch, "Reddit will begin charging for access to its API" (2023-04-18), https://techcrunch.com/2023/04/18/reddit-will-begin-charging-for-access-to-its-api ; NPR, "Reddit CEO Steve Huffman on blackout" (2023-06-15), https://www.npr.org/2023/06/15/1182457366/reddit-ceo-steve-huffman-its-time-we-grow-up-and-behave-like-an-adult-company
- **PlayStation Plus price rise**: PlayStation Blog (2023-08-30), https://blog.playstation.com/2023/08/30/playstation-plus-monthly-games-for-september-saints-row-black-desert-traveler-edition-generation-zero ; The Verge, "PlayStation Plus prices are being raised by up to $40 per year" (2023-08-30), https://www.theverge.com/2023/8/30/23852353/playstation-plus-prices-increase-essential-extra-premium
- **Xbox Game Pass price rise**: Microsoft price-change PDF (2024-07-09), https://assets.xboxservices.com/assets/42/85/42850801-4997-491d-a5bd-69c5bd7948ac.pdf ; The Verge, "Microsoft is hiking the price of Xbox Game Pass Ultimate" (2024-07-09), https://www.theverge.com/2024/7/9/24195312/microsoft-xbox-game-pass-ultimate-price-increase-standard-subscription
- **Nintendo Expansion Pack**: GamesIndustry.biz, "Nintendo Switch Online + Expansion subscription will cost $50 a year" (2021-10-15), https://www.gamesindustry.biz/nintendo-announces-online-expansion-details ; Nintendo Life, "Release Date And Pricing Revealed" (2021-10-15), https://www.nintendolife.com/news/2021/10/nintendo-switch-online-expansion-pack-release-date-and-pricing-revealed
- **Diablo Immortal**: Activision Blizzard press release (2018-11-02), https://investor.activision.com/news-releases/news-release-details/blizzard-entertainment-unveils-mobile-mmo-action-rpg-diablor ; The Verge, "Diablo Immortal is launching on Android, iOS, and PC on June 2nd" (2022-04-25), https://www.theverge.com/2022/4/25/22285442/diablo-immortal-android-ios-pc-release-date
- **Switch 2 price**: Nintendo, "Nintendo Switch 2 launches June 5 at $449.99" (2025-04-02), https://www.nintendo.com/us/whatsnew/nintendo-switch-2-launches-june-5-bringing-new-forms-of-game-communication-to-life/ ; Nintendo, "Nintendo Maintains Nintendo Switch 2 Pricing" (2025-04-18), https://www.nintendo.com/us/whatsnew/nintendo-maintains-nintendo-switch-2-pricing-retail-pre-orders-to-begin-april-24-in-u-s/

## Counterfactual fork design

Each event has a `fork` injected at round 2 of the 2-round simulation:

- If the real outcome was **Yes** (company reversed), the fork is a **refusal** ("company rejects backlash and keeps the change"). Expected direction: `toward_first` (toward option 1, No).
- If the real outcome was **No** (company kept the change), the fork is a quick **apology and full reversal**. Expected direction: `toward_second` (toward option 2, Yes).

Fork text is at most 120 characters because the feed shows only the first 120 characters of an injected event. The fork tests whether the crowd responds to new information in the expected direction. It is a hypothetical announcement, not a claim about what happened.

## Leakage controls and limits

- Scenarios stop before the outcome; seeds describe the announcement and early reaction only.
- All cases are well-known historical events, so models may have seen the outcomes in training. Prompts do not name the outcome and ask for a simulated crowd reaction, but memorisation cannot be ruled out. This is a backtest, not a blind test.
- The 90-day binary label is a simplification. Some responses are partial (Unity rolled back key parts, WhatsApp delayed the deadline), and others came after more than 90 days (Diablo Immortal launched later; Adobe-style long reversals are not included).
- Base rates are 50/50 with no market signal, so base Brier is 0.500; accuracy 50% is the reference.
- Six personas and a 4-entity map are a compact sketch of each case, not a full social network or a full GraphRAG extraction.
- 18 cases, one seed per model in the first run: read differences smaller than about 0.05 Brier as noise. Results are in `docs/research/track-b-18.md`; Gemini Flash-Lite scored 18/18 on the outcomes, which confirms that these famous cases leak into model memory.
