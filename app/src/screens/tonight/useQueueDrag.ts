import { useState, type DragEvent } from "react";

export type DragHandlers = {
  draggable: true;
  onDragStart: (e: DragEvent) => void;
  onDragOver: (e: DragEvent) => void;
  onDrop: (e: DragEvent) => void;
  onDragEnd: () => void;
};

export type QueueDrag = {
  dragging: string | null;
  insertAt: number | null;
  /** Where the violet line sits on card `index`, if it is the drop target. */
  insertion: (appid: string, index: number) => "before" | "after" | null;
  handlers: (appid: string, index: number) => DragHandlers;
};

function insertionSide(ids: ReadonlyArray<string>, dragging: string | null, over: number | null, appid: string, index: number): "before" | "after" | null {
  if (dragging === null || dragging === appid || over !== index) return null;
  return ids.indexOf(dragging) < index ? "after" : "before";
}

export function useQueueDrag(ids: ReadonlyArray<string>, onMove: (appid: string, toIndex: number) => void): QueueDrag {
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const reset = () => {
    setDragging(null);
    setOver(null);
  };
  return {
    dragging,
    insertAt: over,
    insertion: (appid, index) => insertionSide(ids, dragging, over, appid, index),
    handlers: (appid, index) => ({
      draggable: true,
      onDragStart: (e) => {
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", appid);
        setDragging(appid);
      },
      onDragOver: (e) => {
        if (dragging === null) return;
        e.preventDefault();
        if (over !== index) setOver(index);
      },
      onDrop: (e) => {
        e.preventDefault();
        const from = dragging;
        reset();
        if (from !== null && from !== appid) onMove(from, index);
      },
      onDragEnd: reset,
    }),
  };
}
