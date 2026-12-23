import { describe, expect, it } from "vitest";
import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { appPublicKey, checkManifest, verifyMinisign } from "./build-verify-update.mjs";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const version = JSON.parse(readFileSync(join(repoRoot, "package.json"), "utf8")).version;

// Signature of the bytes "teste\n" made with the release key; the updater's Rust tests use the
// same one, so both verifiers have to agree on it.
const RELEASE_SIGNED_TESTE =
  "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSSFlNWDBiajhBNUZ3RnJyN2ZMdVk3UmlWMVVld1BtVVJNR2tSSTlFYlVqVktabzVxeEdQMHpzTTk0SW5LWm1IVC9aUVJZSkFPSTJkdTY1MXhMS2poOElWdXN2RkpKWXd3PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1MzQ1MDIzCWZpbGU6c2lndGVzdC5iaW4KWWdkQ0xaN2oyNjRrNlBjTTA5RFBwSDBmbkUraEtsbEZRaG8rb2lsa2N2U1NQUDdKOTJRZ04ya3NSb3ZPZld4TElxYlRLR1FNcVU0bzhaU0dNdFF6Qnc9PQo=";

/** A throwaway minisign key, in the same text formats tauri's signer writes. */
function testKey() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
  const id = randomBytes(8);
  const pkLine = Buffer.concat([Buffer.from("Ed"), id, raw]).toString("base64");
  const publicB64 = Buffer.from(`untrusted comment: minisign public key: test\n${pkLine}\n`).toString("base64");
  const signB64 = (data, { prehash = true, comment = "timestamp:1\tfile:x" } = {}) => {
    const message = prehash ? createHash("blake2b512").update(data).digest() : data;
    const sig = sign(null, message, privateKey);
    const sigLine = Buffer.concat([Buffer.from(prehash ? "ED" : "Ed"), id, sig]).toString("base64");
    const global = sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey).toString("base64");
    const text = `untrusted comment: test\n${sigLine}\ntrusted comment: ${comment}\n${global}\n`;
    return Buffer.from(text).toString("base64");
  };
  return { publicB64, signB64 };
}

describe("verifyMinisign", () => {
  it("accepts what the release key signed, with the key compiled into the app", () => {
    expect(() => verifyMinisign(Buffer.from("teste\n"), RELEASE_SIGNED_TESTE, appPublicKey(repoRoot))).not.toThrow();
  });

  it("refuses altered bytes", () => {
    expect(() => verifyMinisign(Buffer.from("teste adulterado\n"), RELEASE_SIGNED_TESTE, appPublicKey(repoRoot))).toThrow();
  });

  it("refuses a signature made by another key", () => {
    const other = testKey();
    const data = Buffer.from("pacote");
    expect(() => verifyMinisign(data, other.signB64(data), other.publicB64)).not.toThrow();
    expect(() => verifyMinisign(data, other.signB64(data), appPublicKey(repoRoot))).toThrow(/chave/);
  });

  it("checks the legacy format and the trusted comment too", () => {
    const key = testKey();
    const data = Buffer.from("pacote");
    expect(() => verifyMinisign(data, key.signB64(data, { prehash: false }), key.publicB64)).not.toThrow();
    // Same signature line, edited trusted comment: the global signature no longer matches.
    const text = Buffer.from(key.signB64(data), "base64").toString().replace("file:x", "file:y");
    expect(() => verifyMinisign(data, Buffer.from(text).toString("base64"), key.publicB64)).toThrow(/comentário/);
  });

  it("refuses text that is not a signature", () => {
    expect(() => verifyMinisign(Buffer.from("x"), "nao-e-base64", appPublicKey(repoRoot))).toThrow();
  });
});

describe("checkManifest", () => {
  const asset = "Boladao-Instalador.exe";
  const goodUrl = `https://github.com/aekasota/BOLADAO/releases/download/v${version}/${asset}`;

  function fixture(manifest) {
    const dir = mkdtempSync(join(tmpdir(), "boladao-verify-"));
    writeFileSync(join(dir, asset), "teste\n");
    writeFileSync(join(dir, "latest.json"), JSON.stringify(manifest));
    return dir;
  }

  it("accepts a manifest for this version, its asset and the release key", async () => {
    const dir = fixture({ version, url: goodUrl, signature: RELEASE_SIGNED_TESTE, notes: "", pub_date: "" });
    try {
      expect(await checkManifest(repoRoot, join(dir, "latest.json"), join(dir, asset), asset)).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("names every problem: version, address and signature", async () => {
    const dir = fixture({
      version: "9.9.9",
      url: "https://example.org/Boladao-Instalador.exe",
      signature: RELEASE_SIGNED_TESTE,
    });
    try {
      writeFileSync(join(dir, asset), "teste adulterado\n");
      const problems = (await checkManifest(repoRoot, join(dir, "latest.json"), join(dir, asset), asset)).join("\n");
      expect(problems).toContain("9.9.9");
      expect(problems).toContain("example.org");
      expect(problems).toContain("assinatura");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  // The installer and manifest of the published 1.3.0 stay on the release machine (not in Git).
  const published = join(repoRoot, "instalador");
  it.skipIf(!existsSync(join(published, "latest.json")))("verifies a real installer signed by the release key", () => {
    const manifest = JSON.parse(readFileSync(join(published, "latest.json"), "utf8").replace(/^\uFEFF/, ""));
    const data = readFileSync(join(published, asset));
    if (manifest.url.endsWith(`/${asset}`)) {
      expect(() => verifyMinisign(data, manifest.signature, appPublicKey(repoRoot))).not.toThrow();
    }
  });
});
