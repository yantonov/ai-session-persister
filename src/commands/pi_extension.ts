import { spawn } from "node:child_process";
import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";

const COMMAND = "ai-session-persister";

function store(ctx: ExtensionContext): Promise<void> {
  const transcript = ctx.sessionManager.getSessionFile();
  if (!transcript) return Promise.resolve();

  return new Promise((resolve) => {
    const report = (message: string) => {
      ctx.ui.notify(`${COMMAND}: ${message}`, "error");
      resolve();
    };
    const child = spawn(COMMAND, "ARGUMENTS", {
      stdio: ["pipe", "ignore", "pipe"],
      timeout: 30_000,
      windowsHide: true,
    });
    let errors = "";
    child.stderr.on("data", (chunk) => (errors += chunk));
    child.stdin.on("error", () => {});
    child.on("error", (error) => report(error.message));
    child.on("close", (code) => (code === 0 ? resolve() : report(errors.trim() || `exit code ${code}`)));
    child.stdin.end(JSON.stringify({ transcript_path: transcript }));
  });
}

export default function (pi: ExtensionAPI) {
  pi.on("agent_settled", async (_event, ctx) => store(ctx));
  pi.on("session_shutdown", async (_event, ctx) => store(ctx));
}
