import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setApi } from "../../api";
import { createFakeApi } from "../../api/fake";
import { fakeScore } from "../../api/fake/photo";
import { ScoreCard } from "./ScoreCard";

function show(score = fakeScore(), revision = 1, starred = false) {
  const fake = createFakeApi({ photo_score: () => score });
  setApi(fake);
  const view = (r: number) => <ScoreCard id={3} revision={r} starred={starred} />;
  const { rerender } = render(view(revision));
  return { fake, rerender: (r: number) => rerender(view(r)) };
}

describe("The score card", () => {
  it("shows the total, and on focus the lines with signed points, the total and the footer", async () => {
    show();
    const card = await screen.findByTestId("score-card");
    expect(card).toHaveTextContent("Photo score");
    expect(card).toHaveTextContent("133");
    expect(screen.queryByRole("tooltip")).toBeNull();

    fireEvent.focus(card);
    const popup = screen.getByRole("tooltip");
    expect(popup).toHaveTextContent("What made this score");
    const rows = within(popup).getAllByRole("row");
    expect(rows.map((r) => r.textContent)).toEqual([
      "Focusthe whole frame is sharper than 80 % of this album+16",
      "Subject focusits sharpest part is sharper than 90 % of this album+18",
      "Exposurewell exposed+19",
      "Contrasta full range of tones+4",
      "Noisea little grain in smooth areas−2",
      "Colour varietysome colour across the frame+6",
      "Saturationvivid colours+5",
      "Size24 megapixels, large for this album+10",
      "Burstthe best shot of its burst+5",
      "Starstarred+50",
      "Your nudgesUp pressed 2 times more+2",
      "Total133",
    ]);
    expect(within(rows[4]!).getByText("−2")).toHaveClass("ow-score-card__points--minus");
    expect(within(rows[0]!).getByText("+16")).toHaveClass("ow-score-card__points--plus");
    expect(popup).not.toHaveTextContent("next scan");
    expect(popup).toHaveTextContent("Ctrl+Up and Ctrl+Down nudge it by 1. Star +50, hidden −50.");

    fireEvent.blur(card);
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.mouseEnter(card);
    expect(screen.getByRole("tooltip")).toBeInTheDocument();
  });

  it("shows a gold star left of the total only for a starred photo", async () => {
    show(fakeScore(), 1, true);
    const card = await screen.findByTestId("score-card");
    const star = within(card).getByRole("img", { name: "Starred" });
    expect(star).toHaveClass("ow-score-card__star");
    expect(star.nextElementSibling).toBe(within(card).getByText("133"));
  });

  it("shows no star for a photo that is not starred", async () => {
    show();
    const card = await screen.findByTestId("score-card");
    expect(within(card).queryByRole("img", { name: "Starred" })).toBeNull();
  });

  it("draws a total below zero in red, in the card and in the pop-up", async () => {
    show(fakeScore({ total: -40, lines: [{ label: "Hidden", why: "hidden", points: -50 }, { label: "Size", why: "12 megapixels", points: 10 }] }));
    const card = await screen.findByTestId("score-card");
    expect(within(card).getByText("−40")).toHaveClass("ow-score-card__points--minus");
    fireEvent.focus(card);
    const rows = within(screen.getByRole("tooltip")).getAllByRole("row");
    expect(within(rows.at(-1)!).getByText("−40")).toHaveClass("ow-score-card__points--minus");
    expect(within(rows[1]!).getByText("+10")).not.toHaveClass("ow-score-card__points--minus");
  });

  it("says when the photo has not been read yet", async () => {
    show(
      fakeScore({
        analysed: false,
        total: 10,
        lines: [{ label: "Size", why: "12 megapixels", points: 10 }],
      }),
    );
    const card = await screen.findByTestId("score-card");
    expect(card).toHaveTextContent("still reading the photo");
    fireEvent.focus(card);
    expect(screen.getByRole("tooltip")).toHaveTextContent(
      "Focus, exposure and colour are added once the photo has been read.",
    );
  });

  it("says which lines wait for the next scan on a photo read by an older one", async () => {
    show(
      fakeScore({
        remeasure: true,
        total: 39,
        lines: [
          { label: "Focus", why: "the whole frame is sharper than 50 % of this album", points: 10 },
          { label: "Exposure", why: "well exposed", points: 20 },
          { label: "Size", why: "12 megapixels", points: 9 },
        ],
      }),
    );
    const card = await screen.findByTestId("score-card");
    expect(card).not.toHaveTextContent("still reading the photo");
    fireEvent.focus(card);
    const rows = within(screen.getByRole("tooltip")).getAllByRole("row");
    expect(rows.map((r) => r.textContent)).toEqual([
      "Focusthe whole frame is sharper than 50 % of this album+10",
      "Exposurewell exposed+20",
      "Size12 megapixels+9",
      "Subject focus, contrast, noise and saturation are added when the next scan reads this photo again.",
      "Total39",
    ]);
  });

  it("reads the score again when the photo's details are read again", async () => {
    const { fake, rerender } = show();
    await screen.findByTestId("score-card");
    rerender(2);
    await waitFor(() => expect(fake.calls.filter((c) => c.command === "photo_score")).toHaveLength(2));
  });
});
