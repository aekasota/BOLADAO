import { it, expect } from "vitest";
import { emptyEdit, emptyTags, safeStem } from "./metadataModel";

it("o nome de arquivo fica válido no Windows sem perder o que a pessoa escreveu", () => {
  expect(safeStem('Show: "ao vivo" 1/2?')).toBe("Show_ _ao vivo_ 1_2_");
  expect(safeStem("  .praia.  ")).toBe("praia");
  expect(safeStem("100% {n} – ação")).toBe("100% {n} – ação");
  expect(safeStem("CON")).toBe("_CON");
  expect(safeStem("lpt1.txt")).toBe("_lpt1.txt");
  expect(safeStem("console")).toBe("console");
});

it("os metadados começam vazios e a edição do link tem nome", () => {
  expect(emptyEdit).toMatchObject({ ...emptyTags, name: "" });
  expect(emptyTags.cover).toBeNull();
  expect(emptyTags.clear_tags).toEqual([]);
});
