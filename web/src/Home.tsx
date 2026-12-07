import { useCallback, useEffect, useState } from "react";
import { ApiError, fetchConversations, signOut, type ConversationList as List, type Located } from "./api";
import { ConversationList } from "./ConversationList";
import { ConversationView } from "./ConversationView";
import { useRoute } from "./route";
import { InsecureNotice } from "./SignIn";
import { ShowList, useSidebar } from "./sidebar";
import { useTheme } from "./theme";

/** The signed-in app: the conversation list beside (or, on a phone, before)
 *  the open conversation, as in Messages. */
export function Home({ onSignedOut }: { onSignedOut: () => void }) {
  const [list, setList] = useState<List | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useRoute();
  const [theme, setTheme] = useTheme();
  // Desktop only: the list can be hidden so the conversation fills the window.
  const [sidebar, setSidebar] = useSidebar();
  // An item to show once its conversation opens (from a thread elsewhere).
  const [focus, setFocus] = useState<{ conversation: string; index: number } | null>(null);
  const jump = useCallback(
    (to: Located) => {
      setFocus({ conversation: to.conversation, index: to.index });
      setOpen(to.conversation);
    },
    [setOpen],
  );

  useEffect(() => {
    const ctrl = new AbortController();
    fetchConversations(ctrl.signal)
      .then(setList)
      .catch((err: unknown) => {
        if (ctrl.signal.aborted) return;
        if (err instanceof ApiError && err.status === 401) {
          onSignedOut();
          return;
        }
        setError(err instanceof ApiError ? err.message : "The server could not be reached.");
      });
    return () => ctrl.abort();
  }, [onSignedOut]);

  const out = useCallback(() => {
    signOut()
      .catch(() => undefined)
      .finally(() => {
        window.history.replaceState(null, "", "/");
        onSignedOut();
      });
  }, [onSignedOut]);

  const conversation = list?.conversations.find((c) => c.id === open) ?? null;

  return (
    <div
      className="messages"
      data-view={conversation ? "conversation" : "list"}
      data-sidebar={sidebar ? "shown" : "hidden"}
    >
      <div className="pane list-pane">
        <ConversationList
          conversations={list?.conversations ?? []}
          selected={conversation?.id ?? null}
          onOpen={setOpen}
          theme={theme}
          onTheme={setTheme}
          onSignOut={out}
          onHide={() => setSidebar(false)}
        />
        {error && (
          <p className="error pad" role="alert">
            {error}
          </p>
        )}
        {!list && !error && (
          <p className="muted pad" role="status">
            Loading conversations…
          </p>
        )}
        {list && !list.present && (
          <p className="muted pad" data-testid="no-archive">
            No archive yet. Import a backup with <code>imessage-ap ingest</code>.
          </p>
        )}
        <div className="pad">
          <InsecureNotice />
        </div>
      </div>
      <main className="pane conversation-pane">
        {conversation ? (
          <ConversationView
            key={conversation.id}
            conversation={conversation}
            onBack={() => setOpen(null)}
            onSignedOut={onSignedOut}
            focus={focus?.conversation === conversation.id ? focus.index : null}
            onJump={jump}
            onShowList={sidebar ? null : () => setSidebar(true)}
          />
        ) : (
          <>
            {!sidebar && <ShowList onShow={() => setSidebar(true)} floating />}
            <p className="muted nothing-open">
              {list && open ? "That conversation is not in the archive." : "Choose a conversation."}
            </p>
          </>
        )}
      </main>
    </div>
  );
}
