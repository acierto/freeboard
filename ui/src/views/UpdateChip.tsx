import { useI18n } from "../i18n";
import { call, type Commands } from "../lib/api";
import { useStore } from "../store";

/** The version. Freeboard asks for a newer one only when this is clicked. */
export function UpdateChip() {
  const u = useStore((s) => s.update);
  const running = useStore((s) => !!s.core?.run);
  const { t } = useI18n();
  if (!u) return null;
  const go = (cmd: "check_for_update" | "download_update" | "restart_to_update" & keyof Commands) => () => void call(cmd).then((update) => useStore.setState({ update }));
  const v = { v: u.version ?? "", cur: u.current };
  switch (u.stage) {
    case "checking":
      return <button className="chip" disabled>{t("up.checking")}</button>;
    case "available":
    case "installFailed":
      return <button className="chip new" title={u.notes ?? undefined} onClick={go("download_update")}>{t(u.stage === "available" ? "up.available" : "up.failed", v)}</button>;
    case "downloading":
      return <button className="chip" disabled>{t("up.downloading", v)}</button>;
    case "ready":
      // Restarting would end the agent.
      return <button className="chip new" disabled={running} onClick={go("restart_to_update")}>{t("up.restart")}</button>;
    default:
      return <button className="chip" title={t("up.check")} onClick={go("check_for_update")}>{u.stage === "latest" ? t("up.latest", v) : u.stage === "checkFailed" ? t("up.offline", v) : `v${u.current}`}</button>;
  }
}
