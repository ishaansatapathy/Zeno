"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";

import { Notice, Submit } from "@/components/forms/controls";
import { api } from "@/lib/api/client";
import { AFTER_SIGN_IN } from "@/lib/next-path";

import s from "./forms.module.css";
import { describeFailure } from "./messages";

/**
 * The page an email link opens. It does nothing until the button is pressed: mail scanners and
 * link previews open links to look at them, and a link that confirmed on being opened would be
 * used up before the person arrived.
 */
export function ConfirmEmail({ token }: { token: string }) {
  const router = useRouter();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<{ message: string; dead: boolean } | null>(null);

  async function confirm() {
    if (pending) return;
    setPending(true);
    setFailure(null);
    const result = await api.auth.verifyEmail(token);
    if (result.ok) {
      // Confirming signs the person in, so they go straight to their library.
      router.replace(AFTER_SIGN_IN);
      router.refresh();
      return;
    }
    setPending(false);
    setFailure({ message: describeFailure(result.error), dead: result.error.code === "invalid_token" });
  }

  return (
    <div className={s.form}>
      {failure ? <Notice tone="error">{failure.message}</Notice> : null}
      {failure?.dead ? (
        <Link href="/verify-email" className="button">
          Get a new link
        </Link>
      ) : (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void confirm();
          }}
        >
          <Submit pending={pending} pendingText="Confirming…">
            Confirm email
          </Submit>
        </form>
      )}
    </div>
  );
}
