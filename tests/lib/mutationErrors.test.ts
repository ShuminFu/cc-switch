/** CCS-615: every failed mutation is reported unless it opts out. */
import i18n from "i18next";
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { createQueryClient, queryClient } from "@/lib/query/queryClient";
import { SILENT_MUTATION } from "@/lib/query/mutationErrors";

const toastMock = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

async function runFailing(
  error: unknown,
  meta?: Record<string, unknown>,
  client = createQueryClient(),
) {
  const mutation = client.getMutationCache().build(client, {
    mutationFn: () => Promise.reject(error),
    meta,
  });
  await mutation.execute(undefined).catch(() => undefined);
}

beforeAll(() => {
  i18n.addResourceBundle(
    "zh",
    "translation",
    {
      settings: {
        syncEncryption: { errors: { wrongPassphrase: "WRONG PASSPHRASE" } },
      },
      ctx: { save: "Save failed" },
    },
    true,
    true,
  );
});

afterAll(() => {
  i18n.removeResourceBundle("zh", "translation");
  i18n.addResourceBundle("zh", "translation", {}, true, true);
});

beforeEach(() => {
  toastMock.error.mockReset();
});

describe("global mutation error policy (CCS-615)", () => {
  it("is installed on the app query client", () => {
    expect(queryClient.getMutationCache().config.onError).toBeTypeOf(
      "function",
    );
  });

  it("maps AppError codes to localized text", async () => {
    await runFailing("[sync.wrong_passphrase] decrypt: bad tag");
    expect(toastMock.error).toHaveBeenCalledWith("WRONG PASSPHRASE");
  });

  it("falls back to the message without its code prefix", async () => {
    await runFailing("[unknown.code] disk is full");
    expect(toastMock.error).toHaveBeenCalledWith("disk is full");
    await runFailing(new Error("boom"));
    expect(toastMock.error).toHaveBeenLastCalledWith("boom");
  });

  it("still says something for errors without a message", async () => {
    await runFailing(undefined);
    expect(toastMock.error).toHaveBeenCalledWith("common.unknown");
  });

  it("adds a context title when the mutation names one", async () => {
    await runFailing("nope", { errorTitleKey: "ctx.save" });
    expect(toastMock.error).toHaveBeenCalledWith("Save failed", {
      description: "nope",
    });
  });

  it("stays quiet for mutations that report their own errors", async () => {
    await runFailing("handled elsewhere", SILENT_MUTATION);
    expect(toastMock.error).not.toHaveBeenCalled();
  });
});
