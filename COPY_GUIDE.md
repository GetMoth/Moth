# Copy guide (2026-11-14)

Moth's English is the source for 26 machine-translated languages, so it is plain, literal and consistent. Nenad's rule after using the app in Serbian: "more bland and direct", no flourish, only what is needed.

## Names

| Thing | Name | Not |
|---|---|---|
| First screen (recording card, queue, hours a week, goals, suggestions) | Plan | Tonight |
| Charts and history | Stats | Year (the word year as a period is fine) |
| Ordered games to play | Queue | Up next |
| User-made game lists | List | Shelf |
| The month story | Monthly recap | Rewind |
| The bell | Notifications | Needs you |
| Weekly pace setting (`hours_per_week`) | Hours a week | weekly goal |
| Per-game target | goal, Finish by | deadline |
| Play time Moth didn't see | Missed play, Log missed play | missed time, lost play |
| Games to play now | Suggestions | picks |
| Settings section for game detection | Recording | Tracking |
| Suggestion tags | Continue, Return to, New | Keep going, Come back, Start fresh |

## Verbs

- Moth **records** play. Never watch, track or tracker.
- Stores **refresh**. **Sync** is only between devices. **Update** is only the app; edits are **Saved**.
- Sign-in, keyring, session, streak, play time, backlog, on pace.

## Rules

1. Name the thing literally. A title says what the panel shows.
2. No imagery, idioms, jokes or warmth: no night/evening for a day, light/dark, lamp, pile, chapter, credits.
3. One term per concept, everywhere.
4. Buttons are verb + object. Errors: what happened + how to fix. Empty states: "No {things} yet." Confirmations name the action ("Delete list?"). Toggle hints are one sentence starting with a verb.
5. Errors are one fact and one fix: "Disk full" / "Moth can't save." / "Free some space, then retry." No reassurance lines ("your games are safe", "nothing is lost"); games are always safe. A store Moth can't read says "Can't read the game list from {}" / "Moth needs an update."
6. Cut text to what the person needs. Keep facts they must act on: what is deleted, sent or shared, privacy.
7. Contractions for not-forms (couldn't, isn't). Sentence case, no exclamation marks. Times as 21:00.
8. Chart captions don't name colours; themes change them.
9. Theme names (Night, Void, Arctic, Sweetheart, Christmas, Coffee, Paper) stay in English in every language. Badge titles and time-of-day buckets ("Late night 22–06") keep their meaning.

## For translators

- Keep `{}` count and order, or use numbered `{1}` `{2}` when the order must change. Keep fragment edges (leading and trailing spaces).
- Placeholders get plain values: weekday names in the nominative, device, game and store names, durations ("45 min"), dates. Build the sentence so a plain value fits ("Remind me: {}").
- A missing plural form falls back to the language's `|other` form, then English. Add the forms the language needs.
- Keys with one meaning each: `in {}` is the Stats period ("in August", "in 2025"); `on {}` is BOTH a date ("on 24 Aug") and a device, platform or game name ("on PC"): use a bare `{}` unless one form fits both; `of {}` is a game after an hours figure ("120h of Hades"); `Main` is the main-story goal option and `Main navigation` the nav landmark; `Type` is the verb (keypad); `Length` labels an endless game; `Switch` is the Nintendo console; `a week` is a duration ("about a week") and `a week, about` is the unit beside the hours stepper.

## Known follow-ups (code)

- Strings that put a number before a fixed noun ("{} games have never been opened") need real plurals for Slavic languages.
- `in {}` gets either a month or a year; some languages need different words (Italian "in agosto" / "nel 2025").
- Being fixed by Moth Developer (2026-11-18): split "Check", "From {}", "{} copy", "View", "{} in {}" and "Play" (recap) into one key per meaning; translate the "Out {}" release weekday in planner.rs; `in {}` month vs year keys; real plurals for number-before-noun sentences, "{} weeks ago" and "{} hours"; a Finnish object-case key in year_view/collection.rs; the literal "." after the streak sentence in rewind_view/habits.rs; the "Weekly recap" setting is removed (only monthly and yearly recaps).
