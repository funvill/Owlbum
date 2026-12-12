import { beforeEach, describe, expect, it } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { defaultSettings } from "../../api/fake/app";
import { fakeStatus } from "../../api/fake/album";
import { fakeTagger, fakeTaggerList } from "../../api/fake/tagging";
import { seriousFindings } from "../../test/axe";
import { taggingHintText as t } from "../../text/album";
import { useSettingsStore } from "../app/settings";
import { closeSettings, useSettingsOpen } from "../app/settingsOpen";
import { useAlbumStore } from "./session";
import { TaggingHint } from "./TaggingHint";

async function show(fake: FakeApi = createFakeApi(), photos = 12, seen = false) {
  setApi(fake);
  useSettingsStore.setState({ settings: { ...defaultSettings, "tagging.notice_seen": seen }, error: null });
  useAlbumStore.setState({ status: fakeStatus("C:\\Photos", { photos }) });
  render(<TaggingHint />);
  await act(async () => {});
  return fake;
}

const saved = (fake: FakeApi) => fake.calls.filter((c) => c.command === "app_settings_set").map((c) => c.args);

beforeEach(() => {
  closeSettings();
  useAlbumStore.setState({ status: null });
});

describe("the line that says tagging exists (issue 329)", () => {
  it("leads to Settings, downloads nothing and does not come back", async () => {
    const user = userEvent.setup();
    const fake = await show();
    expect(await screen.findByText(t.text)).toBeInTheDocument();
    expect(await seriousFindings(document.body)).toEqual([]);
    await user.click(screen.getByRole("button", { name: t.open }));
    await waitFor(() => expect(useSettingsOpen.getState()).toMatchObject({ open: true, section: "tagging" }));
    expect(saved(fake)).toEqual([{ patch: { "tagging.notice_seen": true } }]);
    expect(new Set(fake.calls.map((c) => c.command))).toEqual(new Set(["tagging_taggers", "app_settings_set"]));
    await waitFor(() => expect(screen.queryByText(t.text)).toBeNull());
  });

  it("is closed for good with its x", async () => {
    const user = userEvent.setup();
    const fake = await show();
    await user.click(await screen.findByRole("button", { name: t.dismiss }));
    expect(saved(fake)).toEqual([{ patch: { "tagging.notice_seen": true } }]);
    await waitFor(() => expect(screen.queryByText(t.text)).toBeNull());
    expect(useSettingsOpen.getState().open).toBe(false);
  });

  it("stays away once seen, with a tagger, without photos and in a view-only album", async () => {
    await show(createFakeApi(), 12, true);
    expect(screen.queryByText(t.text)).toBeNull();
    await show(createFakeApi({ tagging_taggers: () => fakeTaggerList([fakeTagger("keywords", "Keywords", "match_words", "clip-base-q8")]) }));
    expect(screen.queryByText(t.text)).toBeNull();
    await show(createFakeApi(), 0);
    expect(screen.queryByText(t.text)).toBeNull();
  });
});
