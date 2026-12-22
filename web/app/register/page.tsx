import type { Metadata } from "next";

import { AuthShell, FooterLink } from "@/components/auth/AuthShell";
import { RegisterForm } from "@/components/auth/RegisterForm";
import { signInProviders } from "@/lib/api/server";
import { noindex } from "@/lib/noindex";
import { safeNext } from "@/lib/next-path";

export const metadata: Metadata = { title: "Create a Zeno account", robots: noindex };

type Query = Record<string, string | string[] | undefined>;

export default async function Page({ searchParams }: { searchParams: Promise<Query> }) {
  const query = await searchParams;
  const { google } = await signInProviders();
  return (
    <AuthShell
      title="Create your account."
      intro="Record your screen and camera, share a link, and keep every video in one library."
      art={{ doodle: "levitate" }}
      note="Your first link is one recording away."
      // A sign-up with Google keeps where the person was going; one with a password goes through
      // the emailed link, which always lands in the library.
      google={google ? { next: safeNext(query.next), label: "Sign up with Google" } : undefined}
      footer={
        <>
          Already have an account? <FooterLink href="/login">Sign in</FooterLink>
        </>
      }
    >
      <RegisterForm />
    </AuthShell>
  );
}
