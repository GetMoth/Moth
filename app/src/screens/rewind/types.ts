import type { ChapterBody } from "../../bindings/ChapterBody";
import type { RewindChapter } from "../../bindings/RewindChapter";
import type { RewindView } from "../../bindings/RewindView";

export type BodyKind = ChapterBody["kind"];
export type Body<K extends BodyKind> = Extract<ChapterBody, { kind: K }>;
export type BodyProps<K extends BodyKind> = { view: RewindView; chapter: RewindChapter; body: Body<K> };
