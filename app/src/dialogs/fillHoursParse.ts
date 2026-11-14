export const MAX_FILL_HOURS = 10000;

const NUMBER = /^[\d.,]+$/;
const GROUPED = (parts: string[]) => parts.every((p) => /^\d+$/.test(p)) && (parts[0] ?? "").length <= 3 && parts[0] !== "0" && parts.slice(1).every((p) => p.length === 3);

/** `data_io::parse_hours` for a plain number of unknown style: the last mark is the decimal mark, and a lone `1,500` reads as thousands. */
function plainNumber(t: string): number {
  const commas = t.split(",").length - 1;
  const dots = t.split(".").length - 1;
  if (commas > 0 && dots > 0) {
    const mark = t.lastIndexOf(",") > t.lastIndexOf(".") ? "," : ".";
    const thousands = mark === "," ? "." : ",";
    return Number(t.split(thousands).join("").replace(mark, "."));
  }
  if (commas > 0) {
    const parts = t.split(",");
    if (parts.length >= 2 && GROUPED(parts)) {
      const asThousands = Number(parts.join(""));
      if (parts.length > 2 || asThousands <= 100000) return asThousands;
    }
    return Number(t.replace(/,/g, "."));
  }
  const parts = t.split(".");
  return parts.length > 2 && GROUPED(parts) ? Number(parts.join("")) : Number(t);
}

/** What `fill_hours::typed_hours` makes of the text; `text_parity.json` holds the cases both sides must agree on. */
export const parseHours = (text: string): number | null => {
  const t = text.trim();
  if (!NUMBER.test(t)) return null;
  const n = plainNumber(t);
  if (!Number.isFinite(n)) return null;
  const rounded = Math.round(n * 100) / 100;
  return rounded > 0 && rounded <= MAX_FILL_HOURS ? rounded : null;
};
