import { beforeEach, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import { appError, createFakeApi } from "../../api/fake";
import { createTaggingFake, fakeCustomModel, fakeLocalModel, fakeModelsState } from "../../api/fake/tagging";
import { taggingSettingsText as t } from "../../text/app";
import { AddModel } from "./AddModel";
import { resetModelQueue } from "./modelQueue";

const w = t.addModel;
const revision = "c8b211833491b1032250462c2b7e53e02f4de336";
const repo = "example/birds";

function show() {
  const fake = createFakeApi(createTaggingFake());
  setApi(fake);
  const added = vi.fn();
  const close = vi.fn();
  render(<AddModel state={fakeModelsState()} onAdded={added} onClose={close} />);
  return { fake, added, close };
}

beforeEach(() => { resetModelQueue(); });

it("chooses a model before naming its output and infers the method", async () => {
  const user = userEvent.setup();
  const { fake } = show();
  expect(screen.queryByText(t.add.templates)).toBeNull();
  expect(screen.queryByRole("textbox", { name: w.output })).toBeNull();
  await user.click(screen.getByRole("button", { name: w.selected("CLIP base") }));
  expect(screen.getByRole("textbox", { name: w.output })).toHaveValue("Keywords");
  expect(screen.getByText(w.detected(t.methods.match_words))).toBeInTheDocument();
  expect(screen.queryByRole("combobox", { name: t.add.method })).toBeNull();
  expect(screen.getByRole("combobox", { name: t.add.words })).toHaveValue("keywords");
  expect(fake.calls.filter((c) => c.command === "tagging_download")).toEqual([]);
});

it("cancels without creating an output or starting a download", async () => {
  const user = userEvent.setup();
  const { fake, close } = show();
  await user.click(screen.getByRole("button", { name: w.selected("Florence-2 base") }));
  await user.click(screen.getByRole("button", { name: t.cancel }));
  expect(close).toHaveBeenCalledOnce();
  expect(fake.calls).toEqual([]);
});

it("adds and downloads only on confirmation and does not start the album", async () => {
  const user = userEvent.setup();
  const { fake, added } = show();
  await user.click(screen.getByRole("button", { name: w.selected("CLIP base") }));
  await user.click(screen.getByRole("button", { name: /^Add Model and download/ }));
  await waitFor(() => expect(added).toHaveBeenCalledOnce());
  expect(fake.calls.filter((c) => c.command === "tagging_tagger_add")).toHaveLength(1);
  expect(fake.calls.filter((c) => c.command === "tagging_download").map((c) => c.args)).toEqual([{ model: "clip-base-q8" }]);
  expect(fake.calls.filter((c) => c.command === "tagging_start")).toEqual([]);
});

it("checks a pasted link before registration and uses the inspected commit", async () => {
  const user = userEvent.setup();
  const { fake, added } = show();
  fake.handle("tagging_model_inspect", () => ({ model: fakeCustomModel(repo), revision, folder: null }));
  await user.type(screen.getByRole("textbox", { name: w.link }), `https://huggingface.co/${repo}`);
  await user.click(screen.getByRole("button", { name: w.check }));
  expect(await screen.findByRole("textbox", { name: w.output })).toHaveValue("Species");
  expect(fake.calls.map((c) => c.command)).toEqual(["tagging_model_inspect"]);
  await user.click(screen.getByRole("button", { name: /^Add Model and download/ }));
  await waitFor(() => expect(added).toHaveBeenCalledOnce());
  expect(fake.calls.find((c) => c.command === "tagging_custom_add")?.args).toEqual({ repo, revision });
});

it("offers a useful next step when a pasted model is incompatible", async () => {
  const user = userEvent.setup();
  const { fake } = show();
  fake.handle("tagging_model_inspect", () => { throw appError("model_not_usable", "No compatible ONNX file."); });
  await user.type(screen.getByRole("textbox", { name: w.link }), "example/unsupported");
  await user.click(screen.getByRole("button", { name: w.check }));
  expect(await screen.findByRole("alert")).toHaveTextContent(w.incompatible);
  expect(screen.getByRole("button", { name: w.selected("CLIP base") })).toBeInTheDocument();
  expect(fake.calls.map((c) => c.command)).toEqual(["tagging_model_inspect"]);
});

it("previews a local folder without copying it, then imports on confirmation", async () => {
  const user = userEvent.setup();
  const { fake, added } = show();
  const model = fakeLocalModel();
  fake.handle("tagging_model_folder_inspect", () => ({ model: { ...model, state: "absent", bytes_present: 0 }, revision, folder: "C:/models/birds" }));
  await user.click(screen.getByRole("button", { name: t.add.addFolder }));
  await screen.findByRole("textbox", { name: w.output });
  expect(fake.calls.map((c) => c.command)).toEqual(["tagging_model_folder_inspect"]);
  await user.click(screen.getByRole("button", { name: /^Add Model and copy/ }));
  await waitFor(() => expect(added).toHaveBeenCalledOnce());
  expect(fake.calls.find((c) => c.command === "tagging_model_folder_add")?.args).toEqual({ folder: "C:/models/birds", revision });
  expect(fake.calls.filter((c) => c.command === "tagging_download")).toEqual([]);
});

it("refuses an empty name and invalid settings before registering anything", async () => {
  const user = userEvent.setup();
  const { fake } = show();
  await user.click(screen.getByRole("button", { name: w.selected("CLIP base") }));
  await user.clear(screen.getByRole("textbox", { name: w.output }));
  await user.click(screen.getByRole("button", { name: /^Add Model and download/ }));
  expect(screen.getByRole("textbox", { name: w.output })).toHaveAttribute("aria-invalid", "true");
  expect(fake.calls).toEqual([]);
});

it("keeps custom words and scoring choices in the named output", async () => {
  const user = userEvent.setup();
  const { fake, added } = show();
  await user.click(screen.getByRole("button", { name: w.selected("CLIP base") }));
  await user.selectOptions(screen.getByRole("combobox", { name: t.add.words }), "own");
  await user.type(screen.getByRole("textbox", { name: t.add.ownWords }), "receipt, whiteboard");
  await user.type(screen.getByRole("spinbutton", { name: t.add.threshold }), "0.3");
  await user.type(screen.getByRole("spinbutton", { name: t.add.maxLabels }), "2");
  await user.click(screen.getByRole("button", { name: /^Add Model and download/ }));
  await waitFor(() => expect(added).toHaveBeenCalledOnce());
  const call = fake.calls.find((c) => c.command === "tagging_tagger_add");
  expect(call?.args).toMatchObject({ tagger: { method: "match_words", options: { words: "own", own_words: ["receipt", "whiteboard"], threshold: 0.3, max_labels: 2 } } });
});
