import { useEffect, useState } from "react";
import { Check, Image, LoaderCircle, Plug, Save } from "lucide-react";
import { Badge, Button, Field, Input } from "@/components/ui";
import { ipc, type ComicImageConfig } from "@/lib/ipc";
import { ApiKeyField } from "./ApiKeyField";

export function ImageModelSettings({ onSaved }: { onSaved?: () => void }) {
  const [config, setConfig] = useState<ComicImageConfig>({
    baseUrl: "",
    model: "qwen-image-3.0-pro",
    size: "1024x1024",
    hasApiKey: false,
  });
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [feedback, setFeedback] = useState<{
    ok: boolean;
    text: string;
  } | null>(null);
  useEffect(() => {
    let active = true;
    void ipc
      .comicImageConfig()
      .then((value) => {
        if (active) setConfig(value);
      })
      .catch((error: unknown) => {
        if (active) setFeedback({ ok: false, text: String(error) });
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  const persist = async () => {
    const saved = await ipc.comicImageConfigSave({
      baseUrl: config.baseUrl,
      model: config.model,
      size: config.size,
      apiKey: key.trim() || null,
    });
    setConfig(saved);
    setKey("");
    return saved;
  };
  const run = async (test: boolean) => {
    setBusy(true);
    setFeedback(null);
    try {
      await persist();
      if (test) {
        const result = await ipc.comicImageTest();
        setFeedback({
          ok: result.ok,
          text: `${result.message}（${result.latencyMs} ms）`,
        });
      } else {
        setFeedback({ ok: true, text: "生图配置已保存" });
        onSaved?.();
      }
    } catch (error) {
      setFeedback({
        ok: false,
        text: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-label="图像生成配置" className="space-y-4">
      <header className="flex items-start justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-[14px] font-semibold">
            <Image size={16} className="text-teal" />
            图像生成
          </h2>
          <div className="mt-1 text-[11px] text-muted">/images/generations</div>
        </div>
        <Badge tone={config?.hasApiKey ? "teal" : "amber"}>
          {config?.hasApiKey ? "生图密钥已保存" : "未保存生图密钥"}
        </Badge>
      </header>
      {loading && (
        <div
          role="status"
          className="flex items-center gap-2 text-xs text-muted"
        >
          <LoaderCircle size={14} className="animate-spin" />
          正在载入生图配置
        </div>
      )}
      {config && (
        <fieldset disabled={busy || loading} className="min-w-0 space-y-4">
          <Field label="生图 Base URL">
            <Input
              aria-label="生图 Base URL"
              placeholder="https://…/v1"
              value={config.baseUrl}
              onChange={(event) =>
                setConfig({ ...config, baseUrl: event.target.value })
              }
            />
          </Field>
          <Field label="生图模型">
            <Input
              aria-label="生图模型名"
              value={config.model}
              onChange={(event) =>
                setConfig({ ...config, model: event.target.value })
              }
            />
          </Field>
          <Field label="图片尺寸">
            <select
              aria-label="生图尺寸"
              value={config.size}
              onChange={(event) =>
                setConfig({ ...config, size: event.target.value })
              }
              className="focus-ring h-10 w-full rounded-lg border border-line-strong bg-paper-raised px-3 text-[12px] text-ink"
            >
              {[
                "1024x1024",
                "1024x1536",
                "1536x1024",
                "1024x1792",
                "1792x1024",
              ].map((size) => (
                <option key={size}>{size}</option>
              ))}
            </select>
          </Field>
          <ApiKeyField
            label="生图 API Key"
            saved={config.hasApiKey}
            value={key}
            onChange={setKey}
          />
          <div className="flex flex-wrap justify-end gap-2">
            <Button
              size="sm"
              icon={<Plug size={13} />}
              disabled={!config.baseUrl.trim() || !config.model.trim()}
              onClick={() => void run(true)}
            >
              检查生图连接
            </Button>
            <Button
              size="sm"
              tone="primary"
              icon={
                busy ? (
                  <LoaderCircle size={13} className="animate-spin" />
                ) : (
                  <Save size={13} />
                )
              }
              disabled={!config.baseUrl.trim() || !config.model.trim()}
              onClick={() => void run(false)}
            >
              保存生图配置
            </Button>
          </div>
        </fieldset>
      )}
      {feedback && (
        <div
          role={feedback.ok ? "status" : "alert"}
          className={`flex items-start gap-2 break-words text-[12px] leading-6 ${feedback.ok ? "text-teal" : "text-coral"}`}
        >
          {feedback.ok && <Check size={13} className="mt-1 shrink-0" />}
          <span>{feedback.text}</span>
        </div>
      )}
    </section>
  );
}
