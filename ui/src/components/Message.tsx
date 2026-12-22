import { rich } from "../i18n";

const cells = (l: string) => l.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());

/** An agent's message: bold, code and tables of its Markdown; the rest as is. */
export function Message({ text }: { text: string }) {
  const blocks: { table: boolean; lines: string[] }[] = [];
  for (const l of text.split("\n")) {
    const table = /^\s*\|.*\|\s*$/.test(l);
    const last = blocks.at(-1);
    if (last?.table === table) last.lines.push(l);
    else blocks.push({ table, lines: [l] });
  }
  return blocks.map((b, i) => {
    if (!b.table || b.lines.length < 2) return <p key={i}>{rich(b.lines.join("\n").trim())}</p>;
    const [head, ...rows] = b.lines.filter((l) => !/^[\s|:-]+$/.test(l)).map(cells);
    return (
      <table key={i}>
        <thead><tr>{(head ?? []).map((c, j) => <th key={j}>{rich(c)}</th>)}</tr></thead>
        <tbody>{rows.map((r, j) => <tr key={j}>{r.map((c, k) => <td key={k}>{rich(c)}</td>)}</tr>)}</tbody>
      </table>
    );
  });
}
