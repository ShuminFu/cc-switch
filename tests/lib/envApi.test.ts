import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { checkAllEnvConflicts } from "@/lib/api/env";
import { server } from "../msw/server";

describe("checkAllEnvConflicts", () => {
  it("checks Grok Build alongside the other apps (CCS-290)", async () => {
    const requested: string[] = [];
    server.use(
      http.post(
        "http://tauri.local/check_env_conflicts",
        async ({ request }) => {
          const { app } = (await request.json()) as { app: string };
          requested.push(app);
          return HttpResponse.json(
            app === "grokbuild"
              ? [
                  {
                    varName: "XAI_API_KEY",
                    varValue: "xai-stale",
                    sourceType: "file",
                    sourcePath: "/home/u/.bashrc:1",
                    app,
                  },
                ]
              : [],
          );
        },
      ),
    );

    const results = await checkAllEnvConflicts();

    expect(requested.sort()).toEqual([
      "claude",
      "codex",
      "gemini",
      "grokbuild",
    ]);
    expect(results.grokbuild.map((c) => c.varName)).toEqual(["XAI_API_KEY"]);
  });
});
