import { describe, expect, it } from "vitest";
import { UPDATE_DISCLOSURE, updateStatusLine } from "./updateCopy";

describe("update copy", () => {
  it("discloses the host and that no personal data is sent", () => {
    expect(UPDATE_DISCLOSURE).toContain("GitHub");
    expect(UPDATE_DISCLOSURE).toContain("No personal data");
  });

  it("says nothing while idle and names the version when one is ready", () => {
    expect(updateStatusLine({ kind: "idle" })).toBe("");
    expect(updateStatusLine({ kind: "ready", version: "0.2.0" })).toContain(
      "0.2.0",
    );
  });

  it("tells a .deb install to update from the release page", () => {
    const line = updateStatusLine({ kind: "manualOnly", version: "0.2.0" });
    expect(line).toContain("0.2.0");
    expect(line).toContain("release page");
  });

  it("keeps the offline line quiet and free of technical detail", () => {
    const line = updateStatusLine({ kind: "offline" });
    expect(line).toContain("Could not reach GitHub");
    expect(line).not.toMatch(/error|exception|http/i);
  });
});
