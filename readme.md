# CosmicWatcher

A Rust desktop application for tracking satellites, screening for potential
conjunctions (close approaches), and predicting ground-station visibility
passes — built on live TLE data from [CelesTrak](https://celestrak.org) and
SGP4 propagation.

> **Not a collision-avoidance system.** CosmicWatcher screens on miss
> distance between SGP4-propagated positions, not probability of collision
> (Pc). Real conjunction assessment also folds in position covariance, which
> TLEs don't carry. Treat alerts here as candidates worth a closer look, not
> operational go/no-go decisions.

## Features

### Satellite tracking
- Add any satellite by NORAD catalog ID; TLE data is fetched live from
  CelesTrak and propagated with SGP4.
- Automatic orbit classification (LEO / MEO / GEO) from mean motion.
- Per-satellite detail view: orbital geometry (inclination, eccentricity,
  RAAN, argument of perigee, mean anomaly), flight dynamics (apogee,
  perigee, period, mean motion), and international designator.
- Data-health indicator (Fresh / Aging / Stale) based on TLE age, with a
  tighter staleness threshold for LEO objects (3 days) than MEO/GEO (7 days).
- Tracked satellites persist across restarts and are automatically
  re-fetched in the background once their TLE data passes 1 day old.

### Conjunction screening
- Parallelized (via `rayon`) pairwise screening across all tracked
  satellites.
- Cheap orbital-envelope pre-filter (apogee/perigee overlap) skips pairs
  that can't physically intersect before doing any propagation.
- Coarse scan (30 s steps, 48 h horizon) followed by a fine bisection-style
  refinement window around any close approach, to pin down time of closest
  approach without paying fine-grained cost for the whole horizon.
- Automatically excludes docked/formation-flying pairs (near-identical
  inclination, RAAN, and mean motion) from being flagged as conjunctions.
- Refuses to screen pairs where either satellite's TLE data is stale, and
  surfaces that as a distinct error rather than silently producing a
  possibly-wrong result.

### Ground station visibility
- Enter a ground station's latitude/longitude and get predicted passes for
  any tracked satellite over the next 24 hours.
- Full TEME → ECEF → ENU look-angle pipeline (elevation, azimuth, range)
  using WGS84 Earth parameters.
- AOS/LOS times refined via bisection search for sub-second precision,
  independent of the coarse scan step size.
- Reports peak elevation and azimuth-at-rise for each pass.

### Reliability & persistence
- Background fetching runs on a persistent Tokio runtime with non-blocking
  channel-based communication back to the UI — the app never freezes while
  waiting on the network.
- HTTP requests go through a shared client with a request timeout and a
  descriptive `User-Agent`.
- Fetches are concurrency-limited (max 5 in flight at once) and
  automatically retried with exponential backoff on transient network
  failures, so a burst of requests (e.g. on startup with a large tracked
  list) doesn't trip intermittent failures.
- App state — tracked satellite IDs, ground station coordinates, and
  screening thresholds — persists as JSON in the OS-standard app-data
  directory (not the working directory), so it survives restarts regardless
  of where the binary is launched from.

## Architecture

```
src/
├── main.rs          entry point: loads saved state, spawns initial fetches, launches the UI
├── app.rs            egui UI + TrackerApp state/orchestration
├── apis.rs            CelesTrak fetching: HTTP client, retry/concurrency limiting, TLE parsing
├── physics.rs        orbital math + conjunction screening (SGP4 propagation, distance calc)
├── ground_track.rs   ground-station look angles + pass prediction
├── models.rs          domain types: Satellite, ConjunctionAlert, settings structs
├── storage.rs         persistence: app-data directory resolution, JSON load/save
└── errors.rs          typed error enums (FetchError, ScreeningError)
```

Domain logic (`physics.rs`, `ground_track.rs`, `models.rs`) has no UI
dependencies and is intended to be independently testable; `app.rs` is the
only module that knows about `egui`.

## Recent refactor

The codebase went through a pass to move it from "working prototype" toward
something more production-shaped:

- **Typed errors.** Replaced `Result<T, String>` throughout with `thiserror`
  enums (`FetchError`, `ScreeningError`), so network, not-found, parse, and
  staleness failures are distinguishable instead of matched on text.
- **Persistent, portable settings.** Moved saved state off a text file in
  the working directory and onto a proper per-OS app-data directory (via
  the `directories` crate), storing it as JSON with a schema that can
  evolve (`#[serde(default)]` on newer fields) without breaking old save
  files.
- **Network resiliency.** Added a request timeout, a shared `User-Agent`,
  a semaphore capping concurrent CelesTrak requests, and automatic retry
  with backoff on transient failures — fixing intermittent "network error"
  failures that showed up when many satellites refreshed at once.
- **Crash fix.** Alert sorting now uses `f64::total_cmp` instead of
  `partial_cmp(...).unwrap()`, so a NaN from a bad propagation can no longer
  panic the UI thread.
- **Borrow-checker fix.** The selected-satellite detail panel now clones the
  `Satellite` out of app state instead of holding a borrow across a closure
  that also needs mutable access to other fields.
- **Configurable thresholds.** Conjunction/pass thresholds
  (`coarse_threshold_km`, `alert_threshold_km`, `min_elevation_deg`) moved
  out of hardcoded constants into a `ScreeningThresholds` struct, plumbed
  through screening and pass prediction, and persisted (no in-app UI to
  edit them yet — see Roadmap).
- **Cleanup.** Fixed misnamed functions/structs (`ScreeningResult`,
  `get_orbital_altitude`, `refine_crossing`, etc.), removed dead/commented-out
  code and deprecated/unused imports, and fixed several user-facing text
  typos.

## Running it

```bash
cargo run
```

Then enter a NORAD catalog ID (e.g. `25544` for the ISS) in the search bar
and click **Add**. Once you have 2+ satellites tracked, click **Start
Screening** to run a conjunction pass, or select a satellite and enter
ground-station coordinates to predict passes.

## Known limitations / roadmap

- Screening thresholds are persisted but not yet editable from the UI.
- No automated test coverage yet — `physics.rs` and `ground_track.rs` are
  pure and deterministic, making them the priority targets.
- Uses CelesTrak's legacy `FORMAT=TLE` query; CelesTrak is steering
  integrators toward the CSV/JSON `GP` format (smaller, easier to parse,
  and unaffected by the upcoming move past 5-digit catalog numbers).
- Conjunction screening is O(n²) over the tracked list — fine for a curated
  watchlist, not suitable as-is for screening against the full public
  catalog.
- No CI, license, or packaged releases yet.

## Disclaimer

This is a personal/portfolio project for learning orbital mechanics and
Rust, not an operational space-situational-awareness tool. For real
conjunction assessment, see CelesTrak's SOCRATES reports or Space-Track
Conjunction Data Messages (CDMs), which incorporate covariance-based
probability of collision.