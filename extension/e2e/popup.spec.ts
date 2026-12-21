import { expect, openPopup, test } from "./fixtures";

// The start screen's options. Ticking one must change what depends on it and nothing else: the screen used to be
// built again from nothing, after two questions to the service worker, so the box just ticked was thrown away
// (with the keyboard's place on it), and a click that landed during the swap was lost.

test("ticking an option changes what depends on it and keeps the same screen, with the keyboard where it was", async ({ context, extensionId }) => {
  const popup = await openPopup(context, extensionId);
  const camera = popup.locator("#camera");
  const start = popup.getByRole("button", { name: "Start recording" });
  await expect(start).toBeEnabled();
  const before = await camera.elementHandle();

  // By keyboard: the screen off leaves nothing to record, and its sound has nothing to come from.
  await popup.locator("#screen").focus();
  await popup.keyboard.press("Space");
  await expect(start).toBeDisabled();
  await expect(popup.locator("#systemAudio")).toBeDisabled();
  await expect(popup.locator("#screen")).toBeFocused();

  await camera.focus();
  await popup.keyboard.press("Space");
  await expect(start).toBeEnabled();
  await expect(camera).toBeChecked();
  await expect(camera).toBeFocused();
  // Long enough for a late redraw to have landed.
  await popup.waitForTimeout(2500);
  await expect(camera).toBeFocused();
  expect(await before?.evaluate((element) => element.isConnected), "the screen was built again").toBe(true);

  // And it is remembered.
  await popup.reload();
  await expect(popup.locator("#screen")).not.toBeChecked();
  await expect(popup.locator("#camera")).toBeChecked();
  await popup.locator("#screen").focus();
  await popup.keyboard.press("Space");
  await expect(popup.locator("#systemAudio")).toBeEnabled();
});
