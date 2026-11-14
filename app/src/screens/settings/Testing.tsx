import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useApi } from "../../api";
import type { TestingView } from "../../bindings/TestingView";
import { Button } from "../../components/Button";
import { Input } from "../../components/Input";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { Section } from "./Section";

function Controls({ view, onView }: { view: TestingView; onView: (v: TestingView) => void }) {
  const api = useApi();
  const toast = useToast();
  const [label, setLabel] = useState(view.label ?? "");
  const [note, setNote] = useState("");
  const [titles, setTitles] = useState(true);
  const [exporting, setExporting] = useState(false);
  const fail = (e: unknown) => toast(messageOf(e));
  const saveLabel = (e: FormEvent) => {
    e.preventDefault();
    void api.setTestLabel(label).then((v) => {
      onView(v);
      setLabel(v.label ?? "");
    }, fail);
  };
  const clearLabel = () => {
    setLabel("");
    void api.setTestLabel("").then(onView, fail);
  };
  const mark = (e: FormEvent) => {
    e.preventDefault();
    void api.markTest(note).then(() => setNote(""), fail);
  };
  const exportNow = () => {
    setExporting(true);
    api
      .exportDeveloperBundle(titles)
      .then((sentence) => sentence && toast(sentence), fail)
      .finally(() => setExporting(false));
  };
  return (
    <>
      <p className="st-note">{view.intro}</p>
      <form className="st-name" onSubmit={saveLabel} data-row="test-label">
        <Input label={view.label_title} hint={view.label_hint} maxLength={view.label_max} value={label} onChange={(e) => setLabel(e.target.value)} />
        <Button type="submit" size="sm" disabled={label.trim() === (view.label ?? "")}>
          {view.set_cta}
        </Button>
        {view.label !== null && (
          <Button type="button" size="sm" variant="ghost" onClick={clearLabel}>
            {view.clear_cta}
          </Button>
        )}
      </form>
      <div className="st-row" data-row="export-titles">
        <span className="st-row-text">
          <span className="st-row-label">{view.titles_label}</span>
          <span className="st-row-sub">{view.titles_sub}</span>
        </span>
        <Switch checked={titles} label={view.titles_label} onChange={setTitles} />
      </div>
      <div className="st-row" data-row="export">
        <span className="st-row-text">
          <span className="st-row-label">{view.export_label}</span>
          <span className="st-row-sub">{view.export_sub}</span>
        </span>
        <Button size="sm" variant="secondary" icon="floppy-disk" disabled={exporting} onClick={exportNow}>
          {view.export_cta}
        </Button>
      </div>
      <form className="st-name" onSubmit={mark} data-row="test-mark">
        <Input label={view.note_title} hint={view.note_hint} maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} />
        <Button type="submit" size="sm">
          {view.mark_cta}
        </Button>
      </form>
    </>
  );
}

/** Settings → Help → Testing: the developer switch, and behind it the test label and Mark. */
export function Testing() {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<TestingView | null>(null);
  const load = useCallback(() => api.getTestingView().then(setView, () => undefined), [api]);
  useEffect(() => {
    void load();
  }, [load]);
  if (!view) return null;
  const toggle = (on: boolean) => void api.setDeveloperTools(on).then(setView, (e: unknown) => toast(messageOf(e)));
  return (
    <Section head={{ id: "testing", title: view.title }}>
      <div className="st-row" data-row="testing-switch">
        <span className="st-row-text">
          <span className="st-row-label">{view.switch_label}</span>
          <span className="st-row-sub">{view.switch_sub}</span>
        </span>
        <Switch checked={view.developer} label={view.switch_label} onChange={toggle} />
      </div>
      {view.developer && <Controls view={view} onView={setView} />}
    </Section>
  );
}
