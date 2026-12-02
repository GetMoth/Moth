export type ChoiceProps<T extends string> = {
  value: T;
  onChange: (value: T) => void;
  label: string;
};
