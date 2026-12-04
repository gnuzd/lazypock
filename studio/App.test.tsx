// The Rust root tested from TypeScript: `nsh test` runs this file in a
// headless runner it builds with the crate, and `open(".")` starts the root
// (`nsh.json` "root").
import { expect, open, test } from "nsh/test";

test("opens on the project list", async () => {
  const app = await open(".");
  expect(app.texts()).toContain("lazypock");
  expect(app.texts()).toContain("Add a project");
});

test("a project without a name is refused", async () => {
  const app = await open(".");
  await app.press("Add project");
  expect(app.texts()).toContain("A project needs a name and an admin URL.");
});
