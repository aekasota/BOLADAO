import { it, expect } from "vitest";
import { words } from "./words";

it("escolhe o texto do idioma do app, com PT como padrão", () => {
  expect(words("pt")("Salvar", "Save", "Guardar")).toBe("Salvar");
  expect(words("en")("Salvar", "Save", "Guardar")).toBe("Save");
  expect(words("es")("Salvar", "Save", "Guardar")).toBe("Guardar");
});
