import type { Metadata } from "next";

import { AuthShell, FooterLink } from "@/components/auth/AuthShell";
import { GoogleSignupForm } from "@/components/auth/GoogleSignupForm";
import { noindex } from "@/lib/noindex";

export const metadata: Metadata = { title: "Finish your Zeno account", robots: noindex };

/** Where Google sends someone new: the account is made here, once they have said the rest. */
export default function Page() {
  return (
    <AuthShell
      title="Finish your account."
      intro="Google gave us your email address. The rest is up to you."
      art={{ peep: "peep-14" }}
      note="Almost there."
      footer={
        <>
          Not you? <FooterLink href="/login">Sign in another way</FooterLink>
        </>
      }
    >
      <GoogleSignupForm />
    </AuthShell>
  );
}
