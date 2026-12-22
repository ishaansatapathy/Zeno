"use client";

import { useEffect, useRef, useState } from "react";

import { TextButton } from "@/components/forms/controls";
import { api } from "@/lib/api/client";

import s from "./forms.module.css";
import { describeFailure } from "./messages";

const RESEND_COOLDOWN_SECONDS = 30;

/**
 * "Send it again": for a link that did not arrive. The same answer comes back whether or not an
 * account exists, so this says nothing about who has one. It waits 30 seconds between sends so a
 * double click is not two emails.
 */
export function ResendLink({ email, intro = "Didn't get it?" }: { email: string; intro?: string }) {
  const [wait, setWait] = useState(0);
  const [note, setNote] = useState<{ tone: "info" | "error"; text: string } | null>(null);
  const timer = useRef<ReturnType<typeof setInterval> | null>(null);

  useEffect(() => () => void (timer.current && clearInterval(timer.current)), []);

  async function send() {
    setNote(null);
    setWait(RESEND_COOLDOWN_SECONDS);
    if (timer.current) clearInterval(timer.current);
    timer.current = setInterval(() => {
      setWait((left) => {
        if (left <= 1 && timer.current) clearInterval(timer.current);
        return Math.max(0, left - 1);
      });
    }, 1000);
    const result = await api.auth.resendVerification(email);
    setNote(result.ok ? { tone: "info", text: "Sent again. It can take a minute to arrive." } : { tone: "error", text: describeFailure(result.error) });
  }

  return (
    <div className={s.aside}>
      <p>
        {intro}{" "}
        <TextButton onClick={send} disabled={wait > 0}>
          {wait > 0 ? `Send again in ${wait}s` : "Send it again"}
        </TextButton>
      </p>
      {note ? (
        <p role={note.tone === "error" ? "alert" : "status"} className={note.tone === "error" ? s.bad : undefined}>
          {note.text}
        </p>
      ) : null}
    </div>
  );
}
