import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { setApi } from "../../api";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { appHandlers } from "../../api/fake/app";
import { aboutText as t } from "../../text/app";
import { seriousFindings } from "../../test/axe";
import { AboutDialog } from "./AboutDialog";

let fake: FakeApi;

beforeEach(() => {
  fake = createFakeApi();
  setApi(fake);
});

describe("the About box", () => {
  it("shows the logo, the version, the data folder and the licence", async () => {
    render(<AboutDialog open onClose={() => {}} />);
    const dialog = screen.getByRole("dialog", { name: t.title });
    expect(await screen.findByText(t.name("0.0.0-fake"))).toBeInTheDocument();
    expect(screen.getByText(t.versionLine("0.0.0-fake", "windows", "x86_64"))).toBeInTheDocument();
    expect(screen.getByText("C:\\Users\\sam\\AppData\\Local\\OwlbumData")).toBeInTheDocument();
    expect(screen.getByText("Copyright (c) 2026 Owlbum contributors")).toBeInTheDocument();
    expect(screen.getByText(t.includes)).toBeInTheDocument();
    expect(screen.getByText("ONNX Runtime 1.31.1")).toBeInTheDocument();
    expect(dialog.querySelector("img")).not.toBeNull();
    // OK is focused, so Enter or Esc closes the box.
    expect(screen.getByRole("button", { name: t.ok })).toHaveFocus();
    expect(await seriousFindings()).toEqual([]);
  });

  it("says when the model runtime has not loaded yet", async () => {
    fake = createFakeApi({ app_about: () => ({ ...appHandlers.app_about({}), onnx_runtime: null }) });
    setApi(fake);
    render(<AboutDialog open onClose={() => {}} />);
    expect(await screen.findByText(t.onnxRuntime(null))).toBeInTheDocument();
  });

  it("names the package kind on Linux, and not on Windows", async () => {
    expect(t.versionLine("1.0.0", "windows", "x86_64", "nsis")).toBe("Version 1.0.0 (windows x86_64)");
    expect(t.versionLine("1.0.0", "linux", "x86_64", "dev")).toBe("Version 1.0.0 (linux x86_64)");
    fake = createFakeApi({ app_about: () => ({ ...appHandlers.app_about({}), platform: "linux", package: "appimage" }) });
    setApi(fake);
    render(<AboutDialog open onClose={() => {}} />);
    expect(await screen.findByText("Version 0.0.0-fake (linux x86_64) AppImage")).toBeInTheDocument();
    expect(t.versionLine("0.0.0-fake", "linux", "x86_64", "deb")).toBe("Version 0.0.0-fake (linux x86_64) deb");
  });

  it("opens the repository and the feedback page through Rust, never by itself", async () => {
    const user = userEvent.setup();
    render(<AboutDialog open onClose={() => {}} />);
    await user.click(await screen.findByRole("button", { name: "https://github.com/funvill/Owlbum" }));
    await user.click(screen.getByRole("button", { name: t.feedback }));
    await user.click(screen.getByRole("button", { name: t.author }));
    const opened = fake.calls.map((c) => c.command).filter((c) => c.startsWith("app_open_"));
    expect(opened).toEqual(["app_open_repository", "app_open_feedback", "app_open_author"]);
  });

  it("names the author and no longer carries the network paragraph (issue 263)", async () => {
    render(<AboutDialog open onClose={() => {}} />);
    const dialog = screen.getByRole("dialog", { name: t.title });
    await screen.findByText(t.name("0.0.0-fake"));
    expect(dialog).toHaveTextContent(`${t.createdBy} ${t.author}`);
    expect(dialog).not.toHaveTextContent("Everything stays on this computer");
  });

  it("puts the buttons in two rows, OK alone on the second (issue 263)", async () => {
    render(<AboutDialog open onClose={() => {}} />);
    await screen.findByText(t.name("0.0.0-fake"));
    const links = document.querySelector(".ow-about__links")!;
    const ok = document.querySelector(".ow-about__ok")!;
    expect(links).toContainElement(screen.getByRole("button", { name: t.licence }));
    expect(links).toContainElement(screen.getByRole("button", { name: t.feedback }));
    expect(ok).toContainElement(screen.getByRole("button", { name: t.ok }));
    expect(ok.querySelectorAll("button")).toHaveLength(1);
  });

  it("closes on OK", async () => {
    const user = userEvent.setup();
    let closed = false;
    render(<AboutDialog open onClose={() => (closed = true)} />);
    await user.click(screen.getByRole("button", { name: t.ok }));
    expect(closed).toBe(true);
  });
});
