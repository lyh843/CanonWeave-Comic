import { test, expect } from "@playwright/test";
import path from "node:path";

test("onboarding renders the local-first setup flow", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByText("让每一个故事")).toBeVisible();
  await expect(page.getByText("模型连接")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "创建项目并进入" }),
  ).toBeVisible();
  await page.screenshot({
    path: path.join("test-results", "onboarding.png"),
    fullPage: true,
  });
});

test("browser preview exposes both API fields without pretending to save secrets", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: "模型与 API", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByLabel("文本 API Key", { exact: true }),
  ).toBeVisible();
  await expect(
    dialog.getByLabel("生图 API Key", { exact: true }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "保存文本配置" }).click();
  await expect(
    dialog.getByText("请在桌面应用中保存模型配置和 API Key", { exact: true }),
  ).toBeVisible();
});
