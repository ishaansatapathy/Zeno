import type { Metadata } from "next";

import { AuthShell, FooterLink } from "@/components/auth/AuthShell";
import { EmailForm } from "@/components/auth/EmailForm";
import { noindex } from "@/lib/noindex";

export const metadata: Metadata = { title: "Reset your Zeno password", robots: noindex };

export default function Page() {
  return (
    <AuthShell
      title="Reset your password."
      intro="Enter your email and we'll send a link to choose a new one. An account made with Google can set its first password this way too."
      art={{ doodle: "clumsy" }}
      note="It happens to everyone."
      footer={
        <>
          Remembered it? <FooterLink href="/login">Sign in</FooterLink>
        </>
      }
    >
      <EmailForm kind="reset" cta="Send the link" />
    </AuthShell>
  );
}
