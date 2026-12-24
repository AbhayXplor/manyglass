# 2026 dated event set (`examples/events-2026.json`)

This is a small, hand-written benchmark of eight binary events that happened in 2026. Each scenario uses only information that was public before the event, and each event has a known outcome and a rough pre-event base rate. It exists because the older `examples/events.json` has leaky starting stances and a Brexit option/stance inversion bug, so it cannot be used as an honest accuracy test.

Read any score on this set with the small event count (8) and the caveats below.

## Events and sources

| Id | Date | Question | Outcome | Base rate |
|---|---|---|---|---|
| `wc-2026-final` | 2026-07-19 | Who wins the World Cup final? | Spain (1-0 after extra time) | Spain 57.5%, Argentina 42.5% |
| `va-redistrict-2026` | 2026-04-21 | Do Virginia voters approve the redistricting amendment? | Yes (51.7%) | Yes 52%, No 48% |
| `thailand-referendum-2026` | 2026-02-08 | Does a majority approve a new constitution? | Yes | No 36.6%, Yes 63.4% |
| `brazil-runoff-2026` | 2026-10-25 | Who wins the Brazilian presidential runoff? | Lula (51.79%) | Flavio 51%, Lula 49% |
| `us-house-2026` | 2026-11-03 | Which party wins the US House? | Democratic Party | Democratic 94%, Republican 6% |
| `us-senate-2026` | 2026-11-03 | Which party wins the US Senate? | Democratic Party | Republican 23.5%, Democratic 76.5% |
| `scotland-2026` | 2026-05-07 | Does the SNP win the most seats? | Yes (58 seats) | No 12%, Yes 88% |
| `nz-election-2026` | 2026-11-07 | Which party wins the most seats? | National (40 seats) | Labour 50%, National 50% |

### World Cup final

- FIFA match report and result (Spain 1-0 Argentina after extra time, Ferran Torres 106'): <https://www.fifa.com/en/match-centre/match/17/285023/289290/400021543> and <https://www.fifa.com/en/tournaments/mens/worldcup/2026/articles/spain-argentina-final-report-highlights>.
- Reuters report: <https://www.reuters.com/sports/soccer/spain-battle-past-10-man-argentina-1-0-extra-time-win-world-cup-2026-07-19>.
- Pre-final 90-minute prices (Spain 41.5%, draw 31.5%, Argentina 26.5%, Polymarket, 16 July 2026): <https://cryptoslate.com/predictions/market/worldcup-finals-spain-vs-argentina/>. Splitting the draw evenly gives Spain about 57.5% to lift the trophy. This is a crude split (extra time and penalties have their own dynamics) and is only a baseline.

### Virginia redistricting referendum

- Washington Post-Schar School poll, 26-31 March 2026 (likely voters 52% support, 47% oppose; opponents more motivated): <https://schar.gmu.edu/news/2026-10/washington-post-schar-school-poll-finds-narrow-support-virginia-redistricting>.
- Result: Yes 51.7%, No 48.3% (AP call 22 April 2026): <https://interactives.ap.org/election-results/customers/layouts/organization-layouts/published/47650/27869.html>.
- On 8 May 2026 the Supreme Court of Virginia voided the special election: <https://www.elections.virginia.gov/news-releases/name-34144-en.html>. The benchmark scores the ballot answer ("Did voters approve?"), not the later court ruling. The scenario says nothing about the court case because it was written from the pre-event record.

### Thailand constitutional referendum

- NIDA Poll prediction (31 January-6 February 2026): 54.68% approve, 31.54% disapprove, 13.78% no opinion: <https://nidapoll.nida.ac.th/polls/nida-poll-thailand-referendum-2026-prediction-results> and <https://www.nationthailand.com/news/politics/40062274>.
- Result: 21,621,638 for (60.16% of valid ballots including no-opinion ballots), 11,241,653 against (31.28%), 3,074,330 no opinion; 65.8% Yes among for/against votes: <https://en.wikipedia.org/wiki/2026_Thai_constitutional_referendum>.
- The base rate of 63.4% Yes comes from the NIDA shares with no-opinion excluded. The official counting rule and the poll's no-opinion share add noise to this number.

### Brazil presidential runoff

- Official TSE result: Lula 64,256,232 votes (51.79% of valid votes), Flavio Bolsonaro 59,826,041 (48.21%): <https://www.tse.jus.br/comunicacao/noticias/2026/Outubro/presidente-do-tse-anuncia-reeleicao-de-lula-e-faz-balanco-do-2o-turno-das-eleicoes-2026>.
- First round: Flavio 47.03%, Lula 45.16% (G1): <https://g1.globo.com/politica/eleicoes/2026/noticia/2026/10/25/lula-flavio-bolsonaro-resultado-segundo-primeiro-turno-2026.ghtml>.
- Final polls: Datafolha 51-49 Flavio, Quaest 51-49 Flavio, AtlasIntel 50.8-49.2 Flavio, all within the margin of error: <https://www.riotimesonline.com/brazil-runoff-polls-2026> and <https://polityiq.com/brazil/polls>. The 51/49 base rate follows the final poll average; all final polls had Flavio ahead. This is an upset relative to the polls, so it is a hard test.

### US House and Senate

- AFOS Analytics closing report: Polymarket eve prices 94.50% Democratic House and 76.50% Democratic Senate; eve poll average D+7.66; projected seats about 250-162 House and 54-44 Senate: <https://www.afos-analytics.com/en/report/usa-2026> and <https://huggingface.co/datasets/AFOS-Analytics1/usa-2026-midterms-divergence>.
- Reuters on prediction markets: <https://www.reuters.com/business/finance/prediction-markets-face-us-midterms-test-election-bets-soar-2026-11-03>.
- The House base rate is rounded to [0.94, 0.06] and the Senate to [0.235, 0.765]. The House event is easy for a base-rate follower; the Senate is closer.

### Scottish Parliament election

- Official results: SNP 58, Labour 17, Reform UK 17, Greens 15, Conservatives 12, Liberal Democrats 10: <https://www.parliament.scot/msps/elections/2026-election-results>.
- BBC report: <https://www.bbc.co.uk/news/articles/ckgp5ryv4qno>. SPICe analysis: <https://www.parliament.scot/chamber-and-committees/research-prepared-for-parliament/research-briefings/2026/5/15/sb-2626>.
- The base rate [No 0.12, Yes 0.88] is a rough summary of the SNP's polling lead, not a seat model. The scenario avoids exact poll numbers because the exact campaign averages were not re-checked in this pass.

### New Zealand general election

- Official results: National 40 seats (28.35% party vote), Labour 36 seats (29.88%), Greens 17, ACT 13, NZ First 12, Opportunity 7, Te Pati Maori 5: <https://elections.nz/media-and-news/2026/2026-general-election-official-results> and <https://www.theguardian.com/world/2026/nov/27/new-zealand-nz-election-2026-final-results>.
- Final poll average before the vote: Labour 29.3%, National 27.5%, Greens 14.7%, ACT 10.1%, NZ First 10.0%, Opportunity 6.3%: <https://thecount.co.nz/polls>.
- Labour won the party vote but National won more seats (40 vs 36) because of the MMP electorate and overhang rules. Seat totals were widely seen as too close to call, so the base rate is uniform [0.5, 0.5]. This event is a hard test for a model that only reads party-vote polling.

## Leakage controls

- Scenarios use only pre-event facts. No outcome, court ruling, or post-event result is in the scenario text.
- Every event has six agents. Starting views are balanced around the middle of the scale (starting mean 48.7 to 51.7), so the starting crowd does not pick a winner through extreme stances.
- The winning option is on the low side of the view scale in three events and the high side in five. A simple positive or negative drift cannot win by itself.
- The scale's endpoints are not tied to a party or a preferred answer. Option order follows a consistent public ordering (for example, party A vs party B) rather than the result.
- All eight questions are binary, so `0 = first option` and `100 = last option` map directly to a probability without an arbitrary middle bucket.

## Limits

- Eight events is a very small sample. One event changes mean Brier by about 0.1 and accuracy by 12.5 points. Use this set to find bugs and large effects, not to claim small differences.
- Base rates are hand-rounded from polls or markets. They are a reference, not ground truth. Two events (Brazil and New Zealand seats) were poll misses, which is useful but noisy.
- Scenarios are hand-written and short. A real deployment would include much richer local information and agent personas.
- The original `examples/events.json` (Brexit 2016, UK 2024, World Cup 2022, Champions League 2023) is still bundled for the web UI and older tests until a replacement is chosen. Do not use it for honest accuracy claims: its starting stances encode the outcomes and its Brexit option list/stance mapping is inverted.
