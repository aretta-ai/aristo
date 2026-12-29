type Props = { label: string };

// @aristo intent("The label is rendered as text.", verify = "neural", id = "label_text")
export const Label = ({ label }: Props) => <span>{label}</span>;
