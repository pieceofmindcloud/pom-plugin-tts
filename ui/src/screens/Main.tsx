import { useCallback, useEffect, useRef, useState } from "react";
import { formatBytes, hostVersion, notify, rpc, speak, ui, usePluginI18n } from "../host/runtime";
import { useScreenReady } from "../host/ready";

type VoiceInfo = { id: string; engine: string; name: string; lang: string; gender: string };

type Package = {
  name: string;
  label: string;
  engine: string;
  size: number;
  state: "available" | "downloading" | "unpacking" | "installed";
  received: number;
  error: string | null;
  voices: VoiceInfo[];
  /** Absent on an older plugin library. */
  license?: string;
  license_url?: string;
  commercial?: boolean;
};

const ENGINE_SOURCES = [
  { name: "sherpa-onnx 1.13.8", license: "Apache-2.0", url: "https://github.com/k2-fsa/sherpa-onnx/tree/v1.13.8" },
  { name: "espeak-ng", license: "GPL-3.0-or-later", url: "https://github.com/csukuangfj/espeak-ng/archive/ed530aa113046142eb5115cf2fc9157854d0ffe1.zip" },
];
const REPOSITORY = "https://github.com/pieceofmindcloud/pom-plugin-tts";

type Catalog = {
  packages: Package[];
  engine: { status: "idle" | "starting" | "ready" | "error"; error: string | null };
};

type Reply = { status?: string; error?: string };

const ENGINE_TONE = { idle: "neutral", starting: "amber", ready: "aqua", error: "rose" } as const;

/** The sample sentence in the voice's own language. */
function sample(lang: string, t: (key: string) => string): string {
  const base = lang.split("-")[0];
  return ["pt", "en", "es", "fr", "it", "zh"].includes(base) ? t(`sample.${base}`) : t("sample.en");
}

export function Main() {
  const { t } = usePluginI18n();
  const { PageHeader, Panel, PanelHeader, Button, Badge, Empty, ErrorState } = ui();
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [voice, setVoice] = useState("");
  const [text, setText] = useState("");
  const [speaking, setSpeaking] = useState(false);
  const audio = useRef<HTMLAudioElement | null>(null);

  const load = useCallback(() => {
    rpc<Catalog>("catalog").then(
      (reply) => {
        setCatalog(reply);
        setError(null);
      },
      setError,
    );
  }, []);

  useEffect(load, [load]);
  useScreenReady(catalog !== null || error !== null);

  // Poll while something moves (a download, the engine starting).
  const busy = catalog
    ? catalog.engine.status === "starting" || catalog.packages.some((p) => p.state === "downloading" || p.state === "unpacking")
    : false;
  useEffect(() => {
    if (!busy) return;
    const timer = setInterval(load, 1000);
    return () => clearInterval(timer);
  }, [busy, load]);

  const act = async (op: "download" | "delete", name: string) => {
    const reply = await rpc<Reply>(op, { package: name });
    if (reply.error) void notify({ title: reply.error, level: "warning" });
    load();
  };

  const installed = catalog?.packages.filter((p) => p.state === "installed").flatMap((p) => p.voices) ?? [];
  const chosen = installed.find((v) => v.id === voice) ?? installed.find((v) => v.lang === "pt-BR") ?? installed[0];

  const test = async () => {
    if (!chosen) return;
    setSpeaking(true);
    try {
      const wav = await speak(text.trim() || sample(chosen.lang, t), { voice: chosen.id });
      const url = URL.createObjectURL(wav);
      audio.current?.pause();
      const player = new Audio(url);
      audio.current = player;
      player.onended = () => URL.revokeObjectURL(url);
      await player.play();
    } catch (failure) {
      void notify({ title: t("test.failed"), body: failure instanceof Error ? failure.message : String(failure), level: "error" });
    } finally {
      setSpeaking(false);
    }
  };

  if (error && !catalog) {
    return <ErrorState title={t("main.title")} error={error} onRetry={load} />;
  }

  return (
    <div className="pb-page">
      <PageHeader
        title={t("main.title")}
        subtitle={t("main.subtitle")}
        actions={
          catalog ? (
            <Badge tone={ENGINE_TONE[catalog.engine.status]}>{t(`engine.${catalog.engine.status}`)}</Badge>
          ) : undefined
        }
      />
      {catalog === null ? (
        <p className="pb-muted">{t("main.loading")}</p>
      ) : (
        <>
          {catalog.engine.error ? <p className="pb-error">{catalog.engine.error}</p> : null}
          <Panel>
            <PanelHeader title={t("test.title")} subtitle={t("test.subtitle")} />
            {installed.length === 0 ? (
              <Empty title={t("test.none")} />
            ) : (
              <div className="pb-test">
                <select className="pb-input" value={chosen?.id ?? ""} onChange={(e) => setVoice(e.target.value)}>
                  {installed.map((v) => (
                    <option key={v.id} value={v.id}>
                      {v.name} - {v.lang} ({v.engine})
                    </option>
                  ))}
                </select>
                <input
                  className="pb-input pb-grow"
                  value={text}
                  placeholder={chosen ? sample(chosen.lang, t) : ""}
                  onChange={(e) => setText(e.target.value)}
                />
                <Button
                  size="sm"
                  loading={speaking}
                  disabled={hostVersion() < 13 || catalog.engine.status !== "ready"}
                  onClick={() => void test()}
                >
                  {t("test.speak")}
                </Button>
              </div>
            )}
          </Panel>
          <Panel>
            <PanelHeader title={t("packages.title")} subtitle={t("packages.subtitle")} />
            <ul className="pb-packages">
              {catalog.packages.map((p) => (
                <li key={p.name}>
                  <div className="pb-grow">
                    <strong>{p.label}</strong>{" "}
                    <span className="pb-muted">
                      {formatBytes(p.size)} - {t("packages.voices", { count: p.voices.length })}
                    </span>
                    {p.license ? (
                      <div className="pb-license">
                        {t("packages.license")}{" "}
                        {p.license_url ? (
                          <a href={p.license_url} target="_blank" rel="noreferrer">
                            {p.license}
                          </a>
                        ) : (
                          p.license
                        )}
                        {p.commercial === false ? <span className="pb-warn"> - {t("packages.noncommercial")}</span> : null}
                      </div>
                    ) : null}
                    {p.state === "downloading" ? (
                      <div className="pb-bar">
                        <span style={{ width: `${Math.min(100, (p.received / p.size) * 100).toFixed(1)}%` }} />
                      </div>
                    ) : null}
                    {p.error ? <div className="pb-error">{p.error}</div> : null}
                  </div>
                  {p.state === "installed" ? (
                    <Button variant="ghost" size="sm" onClick={() => void act("delete", p.name)}>
                      {t("packages.delete")}
                    </Button>
                  ) : p.state === "available" ? (
                    <Button variant="outline" size="sm" onClick={() => void act("download", p.name)}>
                      {t("packages.download")}
                    </Button>
                  ) : (
                    <Badge tone="amber">{t(`packages.${p.state}`)}</Badge>
                  )}
                </li>
              ))}
            </ul>
          </Panel>
          <Panel>
            <PanelHeader title={t("about.title")} subtitle={t("about.subtitle")} />
            <div className="pb-about" data-testid="tts-about">
              <p>
                {t("about.plugin")}{" "}
                <a href={`${REPOSITORY}/blob/main/LICENSE`} target="_blank" rel="noreferrer">
                  MIT
                </a>
              </p>
              <p>
                {t("about.engine")}{" "}
                <a href={`${REPOSITORY}/blob/main/LICENSE.GPL-3.0`} target="_blank" rel="noreferrer">
                  GPL-3.0-or-later
                </a>
                . {t("about.source")}{" "}
                <a href={`${REPOSITORY}/blob/main/NOTICE`} target="_blank" rel="noreferrer">
                  NOTICE
                </a>
              </p>
              <ul>
                {ENGINE_SOURCES.map((source) => (
                  <li key={source.name}>
                    <a href={source.url} target="_blank" rel="noreferrer">
                      {source.name}
                    </a>{" "}
                    <span className="pb-muted">{source.license}</span>
                  </li>
                ))}
              </ul>
              <h4>{t("about.voices")}</h4>
              <ul>
                {catalog.packages.map((p) => (
                  <li key={p.name}>
                    <strong>{p.label}</strong>{" "}
                    {p.license_url ? (
                      <a href={p.license_url} target="_blank" rel="noreferrer">
                        {p.license ?? t("about.unknown")}
                      </a>
                    ) : (
                      <span>{p.license ?? t("about.unknown")}</span>
                    )}
                    {p.commercial === false ? <span className="pb-warn"> - {t("packages.noncommercial")}</span> : null}
                  </li>
                ))}
              </ul>
              <p className="pb-muted">{t("about.voicesNote")}</p>
            </div>
          </Panel>
        </>
      )}
    </div>
  );
}
