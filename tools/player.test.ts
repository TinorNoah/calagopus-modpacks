import { expect, mock, test } from "bun:test";
mock.module("@/api/axios.ts", () => ({ axiosInstance: {} }));
mock.module("@/lib/safeStorage.ts", () => ({
  safeLocalStorageGet: () => null,
  safeLocalStorageSet: () => true,
}));
const { playerRelease, runtimeMismatch } = await import("../frontend/src/data");
const receipt = {
  project: "mrpack" as const,
  file: "hash",
  backup: "snapshot",
  name: "Test",
  version: "3.1",
  tags: ["1.21.1", "Fabric"],
  required: "0.16.14",
};
test("only link to the exact client release on the provider", () => {
  expect(playerRelease(receipt)).toBeUndefined();
  const modrinth = { project: "2wkV8mHp", version: "Kp9wE8bh", published: "" };
  expect(playerRelease({ ...receipt, modrinth })).toBe(
    "https://modrinth.com/modpack/2wkV8mHp/version/Kp9wE8bh",
  );
  expect(playerRelease({ ...receipt, modrinth: { ...modrinth, version: "../x" } })).toBeUndefined();
  const cf = { ...receipt, project: 11, file: 12, server: 13 };
  const pack = { id: 11, slug: "test" } as import("../frontend/src/data").Pack;
  expect(playerRelease(cf, pack)).toBe(
    "https://www.curseforge.com/minecraft/modpacks/test/files/12",
  );
  expect(playerRelease(cf, { ...pack, id: 10 })).toBeUndefined();
});
test("warn on changed game, loader family, or pinned version", () => {
  expect(runtimeMismatch("Fabric", receipt, receipt.tags, "0.16.14")).toBe(false);
  expect(runtimeMismatch("Fabric", receipt, receipt.tags, "0.17.0")).toBe(true);
  expect(runtimeMismatch("Fabric", receipt, ["Fabric", "1.21.2"])).toBe(true);
  expect(runtimeMismatch("NeoForge", null, ["Forge", "1.21.1"])).toBe(true);
  expect(runtimeMismatch("Minecraft", receipt, ["Forge", "1.21.1"])).toBe(true);
});
