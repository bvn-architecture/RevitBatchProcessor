import type { InputHTMLAttributes } from "react";

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange"> & {
  value: string;
  commit: (text: string) => void;
};

/** Takes what was typed once the field is left, not at every key. */
export function CommitInput({ value, commit, ...rest }: Props) {
  const done = (text: string) => {
    if (text !== value) commit(text);
  };
  return (
    <input {...rest} key={value} defaultValue={value}
           onBlur={(e) => done(e.target.value)}
           onKeyDown={(e) => e.key === "Enter" && done(e.currentTarget.value)} />
  );
}
