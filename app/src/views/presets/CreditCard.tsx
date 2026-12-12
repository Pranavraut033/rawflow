// SPDX-License-Identifier: GPL-3.0-or-later
// The credit view of S06 item 13: plain text only. A link is a button only when the core says it is clickable;
// clicking asks first, then the open-external command is called (S06-A44).
import { useEffect, useState } from "react";
import type { Credit } from "../../bindings/Credit";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
import { errorText, useApi } from "../../ipc/client";

interface Asked {
  author: number;
  link: number;
  url: string;
}

/** The credit card and, when a link was clicked, its confirm dialog. `lineage` is a list, not a picture. */
export function CreditCard({ credit, onError, onAsking }: { credit: Credit; onError(text: string): void; onAsking(asking: boolean): void }) {
  const { commands } = useApi();
  const [asked, setAsked] = useState<Asked | null>(null);
  // The dialog around this card must not take the same Esc that closes the confirm.
  useEffect(() => {
    onAsking(asked !== null);
  }, [asked, onAsking]);

  const open = async () => {
    const a = asked;
    setAsked(null);
    if (!a) return;
    try {
      await commands.openExternal({ credit, author: a.author, link: a.link });
    } catch (e) {
      onError(errorText(e));
    }
  };

  return (
    <div className="flex flex-col gap-1 rounded border border-rf-line p-2">
      <b>Credit</b>
      {credit.description && <p>{credit.description}</p>}
      {credit.authors.length === 0 ? <p>No author is named.</p> : null}
      {credit.authors.map((a, ai) => (
        <p key={ai}>
          By {a.name}
          {a.role ? ` (${a.role})` : ""}
          {a.links.map((l, li) => (
            <span key={li}>
              {" — "}
              {l.clickable ? (
                <button type="button" className="underline" onClick={() => setAsked({ author: ai, link: li, url: l.url })}>
                  {l.url}
                </button>
              ) : (
                <span>{l.url}</span>
              )}
            </span>
          ))}
        </p>
      ))}
      <p>Licence: {credit.license ?? "none stated"}</p>
      <p>{credit.verified === "Verified by rawflow" ? "✓ " : "⚠ "}{credit.verified}</p>
      {credit.lineage.length > 0 && (
        <div>
          <span>Based on:</span>
          <ul className="list-disc pl-5">
            {credit.lineage.map((l, i) => (
              <li key={i}>{l}</li>
            ))}
          </ul>
        </div>
      )}
      {asked && (
        <Dialog title="Open link?" role="alertdialog" onClose={() => setAsked(null)} initialFocus="[data-cancel]">
          <p>Open {asked.url} in your browser?</p>
          <div className="flex justify-end gap-2">
            <button type="button" className={btn} data-cancel onClick={() => setAsked(null)}>
              Cancel
            </button>
            <button type="button" className={btnPrimary} onClick={() => void open()}>
              Open
            </button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
