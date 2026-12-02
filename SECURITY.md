# Security policy

## Supported versions

Only the latest release gets security fixes. Moth checks for updates itself (Settings > Help); please
update before reporting, and say which version you use.

## Reporting a vulnerability

Please don't open a public issue for a security problem.

1. **Preferred:** GitHub private vulnerability reporting. Open the repository's **Security** tab and choose
   **Report a vulnerability**. Only the maintainer sees the report.
2. **Fallback:** email <mothtracker@gmail.com> with "Security" in the subject.

Include what an attacker can do, the steps to reproduce it, the Moth version and platform, and a proof of
concept if you have one. Leave out real tokens, passwords and personal data; a made-up value shows the
problem just as well.

## What happens next

- We acknowledge your report within 7 days.
- We confirm or rule out the problem, agree a fix and a release date with you, and keep you posted.
- We disclose 90 days after the report at the latest, or earlier once a fixed release is out. If you want
  to be credited in the release notes, tell us the name to use.

## Scope

In scope:

- The Moth app on every platform it ships for (Linux, Windows, Steam Deck, Android): its handling of store
  sign-ins and keys, device sync and pairing, problem reports, updates and the data it stores.
- The problem-report Worker in `worker/` and the licence Worker in `worker-licences/`.
- The website, getmoth.app.
- The release process: the update manifest, its signature and the files attached to GitHub releases.

Out of scope:

- The stores' own sign-in pages and services (Steam, GOG, Epic, itch.io, Xbox, PlayStation, Nintendo, EA):
  report those to the store.
- Attacks that need physical access to an unlocked device, or an account on it that can already read the
  user's files.
- Missing hardening with no attack that uses it (for example a header with no exploitable page behind it).
- Denial of service by flooding the Workers or the website.
