import { defineConfig } from "intended";

export default defineConfig({
  include: ["e2e/**/*.intent.ts"],
  isolation: "intent",
  timeout: 90_000,
  limits: { package: 1 },
});
