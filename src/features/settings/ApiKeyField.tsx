import { useState } from "react";
import { Eye, EyeOff } from "lucide-react";
import { Field, Input } from "@/components/ui";

export function ApiKeyField({
  label,
  saved,
  value,
  onChange,
}: {
  label: string;
  saved: boolean;
  value: string;
  onChange: (value: string) => void;
}) {
  const [visible, setVisible] = useState(false);
  return (
    <Field label={label} hint={saved ? "已保存 · 留空保留" : "尚未保存"}>
      <div className="relative">
        <Input
          aria-label={label}
          type={visible ? "text" : "password"}
          autoComplete="new-password"
          spellCheck={false}
          className="pr-10"
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={saved ? "留空保留已保存密钥" : "API Key"}
        />
        <button
          type="button"
          aria-label={`${visible ? "隐藏" : "显示"}${label.replace(" API Key", "密钥")}`}
          title={visible ? "隐藏输入" : "显示输入"}
          onClick={() => setVisible(!visible)}
          className="absolute right-1 top-1 flex h-8 w-8 items-center justify-center rounded text-muted hover:bg-ink/5 focus-visible:outline-2 focus-visible:outline-teal"
        >
          {visible ? <EyeOff size={15} /> : <Eye size={15} />}
        </button>
      </div>
    </Field>
  );
}
