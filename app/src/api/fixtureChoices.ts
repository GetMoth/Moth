import type { ChoiceQuestion } from "../bindings/ChoiceQuestion";
import type { RememberedChoices } from "../bindings/RememberedChoices";
import type { MothApi } from "./MothApi";

/** The remembered-choices half of the dev fixture: one open question, answering removes it and "Always" saves a rule. Only imported behind `import.meta.env.DEV`. */

type Api = Pick<MothApi, "getChoiceQuestions" | "answerChoice" | "getRememberedChoices" | "forgetChoice" | "undoDecided">;

const QUESTION: ChoiceQuestion = {
  id: "several_running:fixture",
  kind: "several_running",
  title: "Hades and Tunic are both running. Which one are you playing?",
  sub: "Moth could not tell from the window in front.",
  options: [
    { id: "local:hades", label: "Hades" },
    { id: "local:tunic", label: "Tunic" },
  ],
  offers: [{ scope: "*", label: "Always ask me this way" }],
};

export function choicesFixture(): Api {
  let questions: ChoiceQuestion[] = [structuredClone(QUESTION)];
  let remembered: RememberedChoices = { rules: [], decided: [] };
  return {
    getChoiceQuestions: () => Promise.resolve({ items: structuredClone(questions) }),
    answerChoice: (id, option, remember) => {
      questions = questions.filter((q) => q.id !== id);
      if (remember) {
        remembered = {
          ...remembered,
          rules: [...remembered.rules, { kind: "several_running", scope: remember, text: `Which game is being played when several are open: ${option} (everywhere)`, hideOnly: false }],
        };
      }
      return Promise.resolve(remember ? "Saved, and remembered." : "Saved.");
    },
    getRememberedChoices: () => Promise.resolve(structuredClone(remembered)),
    forgetChoice: (kind, scope) => {
      remembered = { ...remembered, rules: remembered.rules.filter((r) => !(r.kind === kind && r.scope === scope)) };
      return Promise.resolve(structuredClone(remembered));
    },
    undoDecided: (id) => {
      remembered = { ...remembered, decided: remembered.decided.filter((d) => d.id !== id) };
      return Promise.resolve(structuredClone(remembered));
    },
  };
}
