# Contributing

Open an issue before starting a large change. Keep pure logic in `moth-core` (no I/O, dates as arguments) and reach data from the frontend only through `app/src/api/MothApi.ts`. Before a pull request run the tests and lints listed in the README (`cargo clippy --all-targets -- -D warnings` for each crate, `npm --prefix app run lint`). Contributions are accepted under GPL-3.0; a contributor licence agreement may be required before merging.
