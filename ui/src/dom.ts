type Child = Node | string;
type Props<T> = { [K in keyof T]?: T[K] } & { data?: Record<string, string> };

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K, props: Props<HTMLElementTagNameMap[K]> = {}, ...children: Child[]
): HTMLElementTagNameMap[K] {
  const { data, ...rest } = props;
  const e = Object.assign(document.createElement(tag), rest);
  Object.assign(e.dataset, data);
  e.append(...children);
  return e;
}
