import { describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { ExifField } from "../../api/bindings/ExifField";
import { appError, createFakeApi } from "../../api/fake";
import type { FakeApi, FakeHandlers } from "../../api/fake";
import { fakeDetail, fakeExif } from "../../api/fake/photo";
import { ExifFacts } from "./ExifFacts";
import type { InfoSaver } from "./typed/save";

function setup(overrides: Partial<FakeHandlers> = {}, disabledReason: string | null = null) {
  const fake = createFakeApi(overrides);
  setApi(fake);
  const saver: InfoSaver = { save: vi.fn(() => Promise.resolve(true)), saved: null, error: null };
  render(<ExifFacts detail={fakeDetail(7)} disabledReason={disabledReason} saver={saver} />);
  return { fake, saver };
}

function calls(fake: FakeApi, command: string) {
  return fake.calls.filter((c) => c.command === command);
}

describe("EXIF values changed in place (issue 280)", () => {
  it("has a pen on the values that can change, and says why on the others", async () => {
    setup();
    await screen.findByText("Model");
    expect(screen.getByRole("button", { name: "Change Model" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Change ExposureTime" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Change Orientation" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Change GPSLatitudeRef" })).not.toBeInTheDocument();
    expect(screen.getByText("Orientation")).toHaveAttribute(
      "title",
      "Orientation (Image). Owlbum does not change this: it describes how the file is stored.",
    );
    expect(screen.getByText("GPSLatitudeRef").getAttribute("title")).toContain("Place section");
  });

  it("saves a typed value with Enter, keeps it in the album and reads the list again", async () => {
    const { fake } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Change Model" }));
    const box = screen.getByRole("textbox", { name: "Model value" });
    expect(box).toHaveValue("Fixture One");
    expect(box).toHaveFocus();
    await userEvent.clear(box);
    await userEvent.type(box, "Hoot 8{Enter}");
    await waitFor(() =>
      expect(calls(fake, "photo_set_exif")).toEqual([
        { command: "photo_set_exif", args: { id: 7, group: "Image", tag: 0x0110, value: "Hoot 8" } },
      ]),
    );
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Model value" })).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Change Model" })).toHaveFocus();
    await waitFor(() => expect(calls(fake, "photo_exif")).toHaveLength(2));
  });

  it("saves when focus leaves, and Esc puts the value back", async () => {
    const { fake } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Change ExposureTime" }));
    await userEvent.type(screen.getByRole("textbox", { name: "ExposureTime value" }), "{Escape}");
    expect(screen.queryByRole("textbox", { name: "ExposureTime value" })).not.toBeInTheDocument();
    expect(calls(fake, "photo_set_exif")).toEqual([]);

    await userEvent.click(screen.getByRole("button", { name: "Change ExposureTime" }));
    const box = screen.getByRole("textbox", { name: "ExposureTime value" });
    await userEvent.clear(box);
    await userEvent.type(box, "1/100");
    await userEvent.tab();
    await waitFor(() =>
      expect(calls(fake, "photo_set_exif")).toEqual([
        { command: "photo_set_exif", args: { id: 7, group: "Exif", tag: 0x829a, value: "1/100" } },
      ]),
    );
  });

  it("shows a refused value under the box and keeps it open", async () => {
    setup({
      photo_set_exif: () => {
        throw appError("invalid_exif", "Type a number such as 2.8, or a ratio such as 1/200.");
      },
    });
    await userEvent.click(await screen.findByRole("button", { name: "Change FNumber" }));
    const box = screen.getByRole("textbox", { name: "FNumber value" });
    await userEvent.clear(box);
    await userEvent.type(box, "f/2{Enter}");
    expect(await screen.findByText("Type a number such as 2.8, or a ratio such as 1/200.")).toBeInTheDocument();
    expect(box).toHaveAttribute("aria-invalid", "true");
  });

  it("marks a changed value and goes back to the file's", async () => {
    const changed: ExifField[] = fakeExif().map((f) =>
      f.name === "Model" ? { ...f, value: "Hoot 8", file_value: "Fixture One" } : f,
    );
    const { fake } = setup({ photo_exif: () => changed });
    expect(await screen.findByText("Hoot 8")).toBeInTheDocument();
    expect(screen.getByText("changed")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Use the file's value" }));
    await waitFor(() =>
      expect(calls(fake, "photo_set_exif")).toEqual([
        { command: "photo_set_exif", args: { id: 7, group: "Image", tag: 0x0110, value: null } },
      ]),
    );
  });

  it("opens the date and time editor for the date taken", async () => {
    setup();
    await userEvent.click(await screen.findByRole("button", { name: "Change DateTimeOriginal" }));
    expect(screen.getByRole("textbox", { name: "Date and time taken" })).toHaveFocus();
  });

  it("has no pens or way back in a view-only album", async () => {
    const changed: ExifField[] = fakeExif().map((f) =>
      f.name === "Model" ? { ...f, value: "Hoot 8", file_value: "Fixture One" } : f,
    );
    setup({ photo_exif: () => changed }, "This album is view-only.");
    await screen.findByText("Hoot 8");
    expect(screen.queryByRole("button", { name: /^Change / })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Use the file's value" })).not.toBeInTheDocument();
    expect(screen.getByText("Orientation")).toHaveAttribute("title", "Orientation (Image)");
  });
});
