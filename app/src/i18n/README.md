# Frontend texts

Most words on screen come from Rust views. Some are written in the components: button labels, aria-labels, tooltips and headings. Those go through `t()` so they can be translated.

## Writing a text

- `t("Move earlier")` gives the translation for the chosen language, or the English text when there is none.
- `t("Move {} earlier", item.name)` fills `{}` slots in order. A translation may number them (`{2} … {1}`) when its word order differs.
- `tp(n, "{} game", "{} games")` is for text that changes with a count. The count fills the first slot. A translation adds one key per plural category, `"{} games|few"`, `"{} games|many"` and so on, the same as moth-core's `tr_plural`. The category comes from the browser's `Intl.PluralRules`.
- The English text is the key, so the call must use a string literal. `keys.test.ts` fails on a variable key.
- Call `t()` while rendering, never at module top level: a module constant would be built before the translations load and stay English.
- A sentence built from data, like "Everything done by 3 March at 6h a week", belongs in the Rust view, not in `t()`.
- Names, numbers and dates that come from Rust are already in the right language; don't wrap them.
- Numbers formatted in TS use `num(n, options)`, the browser's `Intl.NumberFormat` for the chosen language, never `toLocaleString("en-GB")`.
- Dates formatted in TS (`pad/dates.ts`, the TV clock) keep Moth's own short English forms ("Sun 3 Mar") in English. Other languages get `dateIn(date, options)`, the browser's `Intl.DateTimeFormat`, which knows each language's day and month words and their order. Clocks stay 24-hour `HH:MM`.

## Where the keys and translations live

- `moth-core/src/i18n/ui_keys.json` lists every key. After adding or changing a `t()` text, run `UPDATE_UI_KEYS=1 npx vitest run src/i18n` in `app/`. Without it the keys test fails.
- Translations are in `moth-core/src/i18n/catalogues/ui/<code>.json`. Rust copy has its own files one folder up, so the two never conflict.
- Every language must translate every key. `keys.test.ts` fails when a UI catalogue misses one, and moth-core's `every_catalogue_has_every_rust_and_ui_key` fails for Rust and UI keys alike. Machine drafts are fine; they improve from user feedback. Before 2026-12-02 nothing checked this and 13 keys slipped through in every language.
- At startup `main.tsx` loads `api.uiCopy()`: the entries for the chosen language. Changing the language reloads the app.
- No "check" word where the English has none (review C1, 2026-12-05). A translation follows the English verb: "see", "ask", "test", "look into", "make sure", never a check/verify/inspect word (ja 確認/チェック, ko 확인/체크/점검, zh 检查/确认, de prüfen, fr vérifier, he בדיקה, ...). Japanese "Moth can see" is 把握, "asks" is たずねる; ticking a box is 印を付ける in Japanese and 표시 in Korean. Kept on purpose: a confirm button or "type DELETE to confirm" (確認, 확인, 确认), "controller", "Parental Controls", "two-step" authenticator terms, the Polish TV test card term "Obraz kontrolny", and words that only contain the letters (French échec, Finnish viikolla).
- A `{}` filled with a setting name ("{} turned on.") gets a phrasing that needs no agreement with it: the names are singular, plural and verb phrases. es/fr/it/pt/he agree with "option" instead ("Option activée : {}."), sv says "{} är på.". Arabic says "update" (the app) with ترقية/رقِّ and "refresh" (stores and data) with تحديث; sync is مزامنة.
- A count inside a sentence goes through `tr_plural` / `tr_plural_with`, never `tr_with` with a bare number. A bare number gave "in 1 days" in English and "2 slev" in Czech (review F11).
- A date inside a sentence comes from `i18n::day_phrase(lang, date, year, DatePrep)`, not `day_label`. The role (On, By, Around, After, From and To for the two ends of a move, Until, Since) picks the form. Italian, French, Spanish, German, Dutch and Russian get the preposition with the date, because it joins with the article or the day ("dall'8 mar", "all'11 mar", "le 1er mars", "du 1er mars", "después del 3 mar", "am 5. Mär"). Estonian and Latvian get the case ending ("5. märtsil", "no 5. marta"). Those catalogue texts leave the preposition out; every other language gets the plain `day_label` and keeps the preposition in its text. `i18n::joins_date` names the eight languages. `day_phrase_dow` is the On form with the weekday ("am Mo 5. Mär", "le lun. 5 mars", "E 5. märtsil"); Italian drops the article before a weekday ("lun 5 mar"). Czech, Danish, Norwegian and Swedish write the weekday in lower case there ("pá 8. kvě"). Russian From and Since say "со 2 мая" for the second. Since is "seit dem", "depuis le", "desde el", "dal", "sinds", "с", the Estonian elative ("5. märtsist") and Latvian "kopš" with the genitive. The "since {}" key is shared with the frontend's clock ("since 20:15"), so it keeps its preposition and must read right with a time and a date (Turkish "{} itibarıyla", Italian "dalle {}" because Italian takes the date through `day_phrase`), and the Year's since line uses `day_phrase` alone in the eight languages (`year_view::time::since_day`).
- `i18n::in_month` says "in March" with a case ending where the language needs one: Finnish maaliskuussa, Estonian märtsis, Latvian martā, Hungarian márciusban (with a year: "maaliskuussa 2025", "2025. aasta märtsis", "2025. gada martā", "2025 márciusában"). Those four languages skip their "in {}" and "in {} {}" texts. Hungarian puts the possessive on the month before the case ending when the year comes first ("2025 márciusában", not "márciusban"). On a phone the Year's key figure puts the label in its own row, and on a desktop the figure's column grows with it, so the longest label ("2025. aasta septembris") does not get a short form.
- `i18n::day_range` writes a run of days in the order `day_label` uses for one day: "7–13 Sep", "7.–13. Sep", "szept. 7–13.", "9月7〜13日".
- The setting a game link clashed on ("Both had {}") has sentence-form keys ("a program path", "a launch setup", "a game folder"), so a translation can give the article or case its frame needs ("einen Spielordner", "složku hry"). merge.rs keeps the bare label in the journal; `choice_words::clash_kind` maps it when the line is read.
- `i18n::weekday_in_sentence` writes the full weekday in lower case in the languages that do so mid-sentence ("lundi", "lunes", "poniedziałek"); the catalogue keeps the capitalised name for labels. Vietnamese lowers every word ("thứ hai", "chủ nhật"), so the two-word names agree. A toast that opens with the weekday (Turkish "Pazartesi için hatırlatma kapalı.") gets its capital back in `toasts::reminder_set`.
- `day_label` and `day_range` write the month in its in-date form: the genitive "мая" in Russian, "maja" in Polish, "maja", "juna", "jula" in Serbian. The other short months in those languages are abbreviations that read the same in either case. The catalogue's "May" stays nominative, because it is also the full month name.
- Short months are lower case in Finnish, Czech and Danish ("8. zář", "8. mar"), because those languages write months in lower case. Short weekdays keep their catalogue case outside Finnish, since they head calendar columns. A sentence that opens with a month label ("{} was your biggest month at {}.") is capitalised after filling.
- When a slot's text ends in a full stop and the sentence's full stop follows it, `tr_with` keeps one: Hungarian "márc. 8." and French "11 nov." end a sentence without "..". An ellipsis after the slot stays as it is. The frontend's `fill` in `t.ts` does the same.

- Two Rust keys are not translations of their English: "Your device is set to English." and "Use English" name the catalogue's own language ("Dein Gerät ist auf Deutsch eingestellt.", "Deutsch verwenden"). First run's Profile step shows them in the device's language when it differs from Moth's (`first_run::device_languages`).

## Checking layouts

In `npm run dev`:
- `?lang=long` stretches every untranslated text by about 40% and adds accents, which shows where longer languages (German, Finnish) will overflow.
- `?dir=rtl` turns the page right to left.
