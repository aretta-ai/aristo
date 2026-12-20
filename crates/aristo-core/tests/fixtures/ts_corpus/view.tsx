// @aristo intent("The caption is escaped by React")
export default function Caption({ text }: { text: string }) {
  return <span className="caption">{text}</span>;
}

// @aristo intent("Uses the supplied renderer for every row")
export const List = <T,>({ items, render }: Props<T>) => (
  <ul>{items.map(item => <li>{render(item)}</li>)}</ul>
);
