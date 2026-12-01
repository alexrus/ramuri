// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import DeactivateDialog from "./DeactivateDialog.svelte";

afterEach(() => cleanup());

describe("DeactivateDialog", () => {
  it("deactivate_waits_and_escape_cancels", async () => {
    let resolve!: () => void;
    const onConfirm = vi.fn(() => new Promise<void>((r) => (resolve = r)));
    const onCancel = vi.fn();
    render(DeactivateDialog, { repoName: "shop", processes: ["npm run dev"], onCancel, onConfirm });
    const dlg = screen.getByRole("dialog");

    await fireEvent.click(screen.getByRole("button", { name: "Deactivate" }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect((screen.getByRole("button", { name: "Deactivate" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent(dlg, new Event("cancel", { cancelable: true }));
    expect(onCancel).not.toHaveBeenCalled();

    resolve();
    await waitFor(() => expect((screen.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(false));
    await fireEvent(dlg, new Event("cancel", { cancelable: true }));
    expect(onCancel).toHaveBeenCalledTimes(1);
  });
});
