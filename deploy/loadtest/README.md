# Load tests

k6 scenarios for the API, run from a container (the image is pinned by digest in `run.sh`), and a seed that gives the
database a realistic size. Nothing here runs in CI: a result is only meaningful on hardware that is written down next
to it.

## Run it

```sh
# 1. A database of its own, so the seed never touches development data.
docker exec deploy-postgres-1 psql -U zeno -c 'create database zeno_load'

# 2. The API as a release build, with the settings a load test needs.
#    TRUSTED_PROXY_HOPS=1: each k6 request carries its own X-Forwarded-For, so the per-address rate limits see many
#    visitors, as they would in production. Without it every request shares one address and is answered 429.
cargo build --release -p zeno-api --bin api
DATABASE_URL=postgres://zeno:zeno@127.0.0.1:5433/zeno_load TRUSTED_PROXY_HOPS=1 DB_MAX_CONNECTIONS=40 \
  PAYMENT_PROVIDER=razorpay RAZORPAY_KEY_ID=rzp_test_loadtest000001 RAZORPAY_KEY_SECRET=load-test-key-secret-0000000000 \
  RAZORPAY_WEBHOOK_SECRET=load-test-webhook-secret RUST_LOG=warn target/release/api      # migrates on start

# 3. Seed: 200 creators, 20 000 published courses, 20 000 students who all share one password hash. Register any
#    account first and copy its hash, so the seed matches whatever argon2 settings the API is built with.
HASH=$(docker exec deploy-postgres-1 psql -U zeno -d zeno_load -Atc "select password_hash from users limit 1")
docker exec -i deploy-postgres-1 psql -U zeno -d zeno_load -v "hash=$HASH" < deploy/loadtest/seed.sql

# 4. A scenario. Variables override the defaults: RATES (arrivals per second, one step each), HOLD (length of a step).
deploy/loadtest/run.sh catalog                       # 50 -> 800 req/s, 70% searches / 30% course pages
deploy/loadtest/run.sh catalog SEARCH_SHARE=1 RATES=100,150,200 HOLD=20s
deploy/loadtest/run.sh login                         # 5 -> 40 sign-ins/s
deploy/loadtest/run.sh webhook                       # signed settlement webhooks, 50 -> 400/s
```

The scenarios use arrival rates, not a fixed number of users: k6 starts requests at the stated rate whether or not the
previous ones have finished, so a service that cannot keep up shows queueing and failures instead of quietly slowing
the test down.

## Where the numbers come from, and what they are not

One laptop (Ryzen 7 7435HS, 8 cores / 16 threads, 15.8 GB) ran **everything**: the API, Postgres and Redis in Docker,
and k6 in Docker. The load generator competes with the thing it measures, so these numbers are lower than a
dedicated host would show, and they say nothing about a network. Nothing sits in front of the API: no Caddy, no CDN,
although the catalogue responses are marked `public, max-age=60`, so in production most repeated requests would not
arrive here. Treat the table as "where this code stops on this machine", and use it to compare changes (below), not as
a capacity promise.

## Results

Release build, 20 000 courses, pool of 40 connections, 20 s per step. "Held" is the highest rate that ran with no
failed requests and no dropped arrivals; for the ramps (course page, sign-in, webhook) the latency is over the whole ramp.

| Scenario | Held | Latency at that rate | Where it fails |
|---|---|---|---|
| course page only | 800 req/s (the top of the ramp) | p50 10 ms, p95 15 ms | not reached |
| search only (after the fixes below) | 150 req/s | p50 49 ms, p95 131 ms | 200 req/s: p95 0.9 s; 300 req/s: p95 3.7 s, 16% of arrivals dropped |
| sign-in (argon2, correct password) | 40 req/s (ramp 5 to 40) | p50 54 ms, p95 67 ms | 100 req/s: p50 0.56 s; stays at about 95 req/s however much is offered |
| signed webhook (event types that change nothing) | 400 req/s (ramp 50 to 400) | p50 9 ms, p95 17 ms | not reached |

Sign-in is bounded by design: password hashing may use as many threads as the machine has (`available_parallelism`,
16 here), because hashing is the cost an attacker pays as well. 95 sign-ins per second is the CPU of this laptop with
the load generator and the database sharing it.

### What the first run found, and the three changes it led to

The first catalogue run (50 to 800 req/s) failed 81% of requests and settled at about 120 req/s with a p50 of 5 s.
Course pages were not the problem; searches were. Each change was measured before the next one:

1. **The typo check read every course.** `or word_similarity(...) >= 0.4` cannot use an index, and one `OR` branch
   without an index is enough to make Postgres read the whole table: 128 ms of the 178 ms query at 20 000 courses.
   Migration 0046 adds a trigram index and the query uses its operator (`<%`). One search for "python" dropped from about 280 ms to
   about 70 ms on an idle machine. Under load this alone changed little (still about 120 req/s), because...
2. **Ranking every match was the real cost.** All matches are ranked before the page is cut. A common word matches
   about 10% of this catalogue (2 000 courses), and `ts_rank_cd` costs about 55 µs a row: 116 ms for one search,
   against about 3 ms with `ts_rank` (the typo term, `word_similarity`, costs about 20 ms of the rest). The cover-density variant also rewards words that sit close together, which is lost
   (the relevance tests in `crates/api/tests/catalog.rs` still pass; nobody has compared the two orderings on real
   queries). With this change search went from 36 req/s to 150 req/s before queueing.
3. **A wrong guess, kept in the record.** The log was full of "time to acquire connection" warnings, so the pool of 10
   looked like the limit. Raising it to 40 changed nothing: the database was busy, not short of connections. The size
   is now `DB_MAX_CONNECTIONS` (default 10, range 1 to 500) because it should be a decision, not a constant, but it is
   not what fixed this.

The warnings were a symptom (all connections waiting on slow queries), not the cause.

## Not covered

- **Playback**: the key request, a playlist, signed segment URLs and heartbeats need a real encrypted video; the seed
  has no videos or enrolments, so none of that is measured. This is the largest gap, since playback is most of the
  traffic a live service would see.
- **Uploads** (presigning parts), the studio, and the key server on their own.
- **Postgres and Redis limits**: CPU and connections were watched while debugging, not recorded per scenario.
- **A ranking comparison** of `ts_rank` against `ts_rank_cd` on real catalogue queries.
- **Cost per thousand viewers, and a capacity statement for a given hardware size**: they need the playback scenario
  and a dedicated host first.
- **Search with lessons**: the seed has none, so the per-course lesson count in the search query is always cheap
  here; a catalogue with real lessons will pay more per row.
