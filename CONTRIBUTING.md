# Contributing

## Ground rules

- **Measure before you claim.** A figure in the docs says whether it was measured here, published
  by someone else, simulated or estimated. Accuracy is quoted only from matches the model never
  saw.
- **No invented results.** If something can't be done or checked, say so where it would be.
- **Nothing leaves the user's computer.** No accounts, no usage tracking, no network calls the user
  didn't ask for.
- **No footage in the repository.** No match video, frames, rosters, faces or appearance data, in
  code, tests or issues. Tests make their own data.
- **Never loosen a check to pass it.**

## Getting set up

See the set-up section of [README.md](README.md). Then:

```powershell
cd ui; npm install; npm run build; cd ..
cargo test --release
cargo clippy --release --all-targets
cargo fmt --all
```

The TypeScript types in `ui/src/bindings` are written from the Rust ones by
`cargo test -p vball-app typescript_types`. Commit them with the change that alters them.

To check the real window (Windows):

```powershell
cargo build --release --features vball-app/testing
cd ui
npm run check-app -- --video <match> --court <courts.json> --court-id <name>
```

It saves screenshots. Look at them: a passing check doesn't mean the screen looks right.

## Where things are

The table in [README.md](README.md#layout). Two rules keep it that way:

- `core`, `geometry`, `identity`, `events` and `stats` read no files and open no network
  connections, so they can be tested with made-up data.
- A statistic keeps the moments it was counted from, so that every number can be watched.

## Adding or changing a model

Models are listed in `models/manifest.toml` with their source, licence, training data, checksum
and settings; see [docs/models.md](docs/models.md). A new model of a `kind` that already exists
needs only an entry there. A new kind needs its pre- and post-processing in `crates/vision`, a
parity check against the author's own code (`training/parity.py`), and measured accuracy in
`RESULTS.md` before the app uses it. Say what its licence allows.

## Choices

Small ones go in `DECISIONS.md` with the alternative and the reason.
