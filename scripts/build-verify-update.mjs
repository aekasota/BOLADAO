// Checks an update manifest the way the installed apps will: the minisign signature against the
// public key compiled into the updater (src-tauri/src/updater/mod.rs), the version against the
// five manifests and the download address against this release. Run it on the files that go up.
// Usage: node scripts/build-verify-update.mjs <latest*.json> <package file> [asset name]
import { createHash, createPublicKey, verify } from "node:crypto";
import { createReadStream, readFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { checkVersions } from "./build-check-versions.mjs";

const RELEASES = "https://github.com/aekasota/BOLADAO/releases/download/";
// DER prefix of an Ed25519 SubjectPublicKeyInfo; the 32 raw key bytes follow.
const ED25519_SPKI = Buffer.from("302a300506032b6570032100", "hex");

/** The public key the app trusts, as the base64 text it keeps in `PUBLIC_KEY`. */
export function appPublicKey(root) {
  const source = readFileSync(join(root, "src-tauri/src/updater/mod.rs"), "utf8");
  const key = source.match(/const PUBLIC_KEY: &str = "([^"]+)"/)?.[1];
  if (!key) throw new Error("PUBLIC_KEY não encontrada em src-tauri/src/updater/mod.rs");
  return key;
}

/** Lines of a base64-wrapped minisign text file (public key or signature). */
function minisignLines(b64, what) {
  const text = Buffer.from(b64.trim(), "base64").toString("utf8");
  const lines = text.split(/\r?\n/).filter((l) => l.length);
  if (!lines[0]?.startsWith("untrusted comment:")) throw new Error(`${what} em formato inválido`);
  return lines;
}

function parsePublicKey(b64) {
  const raw = Buffer.from(minisignLines(b64, "chave pública")[1] ?? "", "base64");
  if (raw.length !== 42 || raw.subarray(0, 2).toString() !== "Ed") throw new Error("chave pública inválida");
  const key = createPublicKey({ key: Buffer.concat([ED25519_SPKI, raw.subarray(10)]), format: "der", type: "spki" });
  return { id: raw.subarray(2, 10), key };
}

function parseSignature(b64) {
  const lines = minisignLines(b64, "assinatura");
  const raw = Buffer.from(lines[1] ?? "", "base64");
  const comment = lines[2]?.startsWith("trusted comment: ") ? lines[2].slice("trusted comment: ".length) : null;
  const global = Buffer.from(lines[3] ?? "", "base64");
  const alg = raw.subarray(0, 2).toString();
  if (raw.length !== 74 || (alg !== "ED" && alg !== "Ed") || comment === null || global.length !== 64) {
    throw new Error("assinatura em formato inválido");
  }
  return { prehashed: alg === "ED", id: raw.subarray(2, 10), sig: raw.subarray(10), comment, global };
}

/** Same rules as minisign-verify in the app: key id, the signature (over the BLAKE2b-512 of the
 * data for "ED"), then the signature of the trusted comment. `data` is the content or, for "ED",
 * its BLAKE2b-512 already computed (`{ blake2b }`). Throws with the reason. */
export function verifyMinisign(data, signatureB64, publicKeyB64) {
  const pk = parsePublicKey(publicKeyB64);
  const s = parseSignature(signatureB64);
  if (!s.id.equals(pk.id)) throw new Error("assinatura feita por outra chave, não pela chave do app");
  if (!s.prehashed && !Buffer.isBuffer(data)) throw new Error("assinatura sem pré-hash exige o arquivo inteiro");
  const message = s.prehashed ? (data.blake2b ?? createHash("blake2b512").update(data).digest()) : data;
  if (!verify(null, message, pk.key, s.sig)) throw new Error("a assinatura não confere com o arquivo");
  if (!verify(null, Buffer.concat([s.sig, Buffer.from(s.comment)]), pk.key, s.global)) {
    throw new Error("o comentário confiável da assinatura foi alterado");
  }
}

async function blake2bOf(path) {
  const hash = createHash("blake2b512");
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest();
}

/** Problems of `manifestPath` as the update for `packagePath` (empty when it is good to publish). */
export async function checkManifest(root, manifestPath, packagePath, asset = basename(packagePath)) {
  const problems = [];
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8").replace(/^\uFEFF/, ""));
  const { version, problems: versions } = checkVersions(root);
  problems.push(...versions);
  if (manifest.version !== version) {
    problems.push(`o manifesto anuncia ${manifest.version}, mas o app é ${version}`);
  }
  const url = `${RELEASES}v${version}/${asset}`;
  if (manifest.url !== url) problems.push(`o endereço é ${manifest.url}, deveria ser ${url}`);
  try {
    let prehashed = true;
    try {
      prehashed = parseSignature(manifest.signature ?? "").prehashed;
    } catch {
      // verifyMinisign below reports the format problem.
    }
    const data = prehashed ? { blake2b: await blake2bOf(packagePath) } : readFileSync(packagePath);
    verifyMinisign(data, manifest.signature ?? "", appPublicKey(root));
  } catch (e) {
    problems.push(`assinatura: ${e.message}`);
  }
  return problems;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const [manifestPath, packagePath, asset] = process.argv.slice(2);
  if (!manifestPath || !packagePath) {
    console.error("Uso: node scripts/build-verify-update.mjs <latest*.json> <pacote> [nome do asset]");
    process.exit(2);
  }
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const problems = await checkManifest(root, manifestPath, packagePath, asset);
  if (problems.length) {
    console.error(`${manifestPath} não pode ser publicado:\n  ${problems.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`${manifestPath}: assinatura, versão e endereço conferidos contra a chave do app`);
}
