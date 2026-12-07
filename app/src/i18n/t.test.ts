import { afterEach, describe, expect, it } from "vitest";
import { dateIn, fill, josa, num, setPseudoLocale, setUiCopy, t, tp } from "./t";

afterEach(() => {
  setUiCopy({});
  setPseudoLocale(false);
});

describe("t", () => {
  it("falls back to the English key and fills slots in order", () => {
    expect(t("Move {} earlier", "Hades")).toBe("Move Hades earlier");
  });

  it("uses the translation and numbered slots", () => {
    setUiCopy({ "Move {} earlier": "{1} nach vorne" });
    expect(t("Move {} earlier", "Hades")).toBe("Hades nach vorne");
  });

  it("keeps unknown slots like moth-core's fill", () => {
    expect(fill("{2} / {1}", ["a", "b"])).toBe("b / a");
    expect(fill("{} {}", ["a"])).toBe("a {}");
  });

  it("keeps a single full stop after a slot that ends in one, like moth-core", () => {
    expect(fill("Moves to {}.", ["11 Oct."])).toBe("Moves to 11 Oct.");
    expect(fill("Moves to {}.", ["11 Oct"])).toBe("Moves to 11 Oct.");
    expect(fill("Moves to {}..", ["11 Oct."])).toBe("Moves to 11 Oct...");
    expect(fill("Wait {}...", ["v1."])).toBe("Wait v1....");
    expect(fill("{1}. {2}.", ["a.", "b"])).toBe("a. b.");
    expect(fill("Moves to {}.", [])).toBe("Moves to {}.");
  });

  it("stretches untranslated text in the pseudo locale and keeps its slots", () => {
    setPseudoLocale(true);
    const long = t("Move {} earlier", "Hades");
    expect(long).toContain("Hades");
    expect(long.length).toBeGreaterThan("Move Hades earlier".length + 4);
  });
});

describe("tp", () => {
  it("picks one or other in English and the CLDR category in a translation", () => {
    expect(tp(1, "{} game", "{} games")).toBe("1 game");
    expect(tp(3, "{} game", "{} games")).toBe("3 games");
    setUiCopy({ "{} games|few": "{} игры", "{} games|many": "{} игр" }, "ru");
    expect(tp(3, "{} game", "{} games")).toBe("3 игры");
    expect(tp(12, "{} game", "{} games")).toBe("12 игр");
  });

  it("uses the language's other form when the exact form is missing, not English", () => {
    setUiCopy({ "{} devices|other": "{} устройства" }, "ru");
    expect(tp(3, "{} device", "{} devices")).toBe("3 устройства");
  });
});

describe("num and dateIn", () => {
  it("keep English as it was and follow the language otherwise", () => {
    expect(num(1234.5, { maximumFractionDigits: 1 })).toBe("1,234.5");
    setUiCopy({}, "de");
    expect(num(1234.5, { maximumFractionDigits: 1 })).toBe("1.234,5");
    expect(dateIn(new Date(2026, 2, 3), { day: "numeric", month: "short" })).toBe("3. März");
  });

  it("Korean picks the particle after a filled-in word from its last syllable, digit or letter", () => {
    setUiCopy({ "Hide {} from your Library?": "{}을(를) 라이브러리에서 숨길까요?", "Go to {}": "{}(으)로 이동", "Is {} the same game as {}?": "{}은(는) {}인가요?" }, "ko");
    expect(t("Hide {} from your Library?", "할로우 나이트")).toBe("할로우 나이트를 라이브러리에서 숨길까요?");
    expect(t("Hide {} from your Library?", "젤다의 전설")).toBe("젤다의 전설을 라이브러리에서 숨길까요?");
    expect(t("Go to {}", "서울")).toBe("서울로 이동");
    expect(t("Go to {}", "라이브러리")).toBe("라이브러리로 이동");
    expect(t("Go to {}", "연말")).toBe("연말로 이동");
    expect(t("Go to {}", "올해 정산")).toBe("올해 정산으로 이동");
    expect(t("Is {} the same game as {}?", "Steam", "Hades")).toBe("Steam은 Hades인가요?");
    expect(josa("Hades", "이(가)")).toBe("가");
    expect(josa("3", "을(를)")).toBe("을");
    expect(josa("2", "을(를)")).toBe("를");
    expect(josa("Celeste (2018)", "을(를)")).toBe("을");
    expect(josa("Celeste", "을(를)")).toBe("를");
    expect(josa("Hollow Knight: Silksong", "을(를)")).toBe("을");
    expect(josa("Pokémon™", "이(가)")).toBe("이");
    expect(josa("★", "을(를)")).toBe("을(를)");
  });

  it("Korean keeps the full stop after a slot, with or without a particle, and never doubles it", () => {
    setUiCopy({ "Added {}.": "{}을(를) 추가했어요.", "Open {}.": "{}.", "Saved {}": "{}(으)로.", "Skip {}...": "{}..." }, "ko");
    expect(t("Added {}.", "Hades")).toBe("Hades를 추가했어요.");
    expect(t("Open {}.", "Hades")).toBe("Hades.");
    expect(t("Open {}.", "Hades.")).toBe("Hades.");
    expect(t("Skip {}...", "Hades")).toBe("Hades...");
    setUiCopy({ "End {}": "{}을(를)." }, "ko");
    expect(t("End {}", "서울")).toBe("서울을.");
    expect(t("End {}", "라이브러리")).toBe("라이브러리를.");
  });

  it("other languages keep a literal 을(를) untouched", () => {
    setUiCopy({ "x {}": "{}을(를)" }, "ja");
    expect(t("x {}", "A")).toBe("A을(를)");
  });
});
