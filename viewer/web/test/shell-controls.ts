import { expect, type Page } from "@playwright/test";

export async function openSnapshotUrl(page: Page, url: string) {
  const direct = page.getByRole("button", {
    name: /^(Open snapshot URL|주소로 열기)$/,
  });
  if (!(await page.getByRole("dialog").isVisible())) {
    if (await direct.isVisible()) {
      await direct.click();
    } else {
      await page.keyboard.press("Control+k");
      await page
        .getByRole("option", { name: /^(Open snapshot URL|주소로 열기)$/ })
        .click();
    }
  }
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox").fill(url);
  await dialog.getByRole("button", { name: /^(Open|열기)$/ }).click();
}

export async function openComparison(page: Page) {
  await page.locator(".shell-command-button").click();
  await page
    .getByRole("option", {
      name: /^(Choose snapshots to compare|비교할 스냅샷 고르기)$/,
    })
    .click();
}

export async function chooseSetting(page: Page, name: string | RegExp) {
  await page.keyboard.press("Control+,");
  const settings = page.locator(".shell-modal-settings");
  await settings.getByText(name, { exact: typeof name === "string" }).click();
  await settings
    .locator(".shell-modal-footer")
    .getByRole("button", { name: /^(Close|닫기)$/ })
    .click();
}

export function chooseLanguage(page: Page, language: string) {
  const label =
    language === "en"
      ? "English"
      : language === "ko"
        ? "한국어"
        : /^(Use browser language|브라우저 설정 따르기)$/;
  return chooseSetting(page, label);
}

export function chooseDirection(page: Page, direction: string) {
  return chooseSetting(
    page,
    direction === "right"
      ? /^(Left to right|왼쪽에서 오른쪽으로)$/
      : /^(Top to bottom|위에서 아래로)$/,
  );
}

export function openWholeSnapshotGaps(page: Page) {
  return page.locator(".shell-gap-total").click();
}

export async function openGapKind(page: Page, kind: string) {
  const button = page.locator(".map-gap-kind").filter({
    has: page.getByText(kind, { exact: true }),
  });
  await expect(button).toBeVisible();
  if ((await button.getAttribute("aria-expanded")) === "false")
    await button.click();
  await expect(button).toHaveAttribute("aria-expanded", "true");
  return button;
}

export async function showSummary(page: Page) {
  await expect(page.locator(".shell-project-name")).toBeVisible();
  const summary = page
    .locator(".shell-rail")
    .getByRole("button", { name: /^(Summary|요약)$/ });
  if ((await summary.getAttribute("aria-current")) !== "page")
    await summary.click();
  await expect(page.locator(".summary-tile")).toHaveCount(4);
}

export async function searchDefinition(page: Page, name: string) {
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page.keyboard.press("Control+k");
  const box = page.locator(".shell-modal-command").getByRole("textbox");
  await box.fill(name);
  await page
    .locator(".shell-modal-command")
    .getByRole("option")
    .filter({ has: page.getByText(name, { exact: true }) })
    .first()
    .click();
}

export async function showOpenProblem(page: Page) {
  const details = page.getByRole("button", {
    name: /^(Show technical details|자세한 오류 보기)$/,
  });
  await expect(details).toBeVisible();
  if ((await details.getAttribute("aria-expanded")) !== "true")
    await details.click();
}
