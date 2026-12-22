import type { Metadata } from "next";

import { arrivalOf } from "@/components/auth/arrivals";
import { AuthShell, FooterLink } from "@/components/auth/AuthShell";
import { LoginForm } from "@/components/auth/LoginForm";
import { googleRefusal } from "@/components/auth/messages";
import { signInProviders } from "@/lib/api/server";
import { noindex } from "@/lib/noindex";
import { safeNext } from "@/lib/next-path";

export const metadata: Metadata = { title: "Sign in to Zeno", robots: noindex };

type Query = Record<string, string | string[] | undefined>;

export default async function Page({ searchParams }: { searchParams: Promise<Query> }) {
  const query = await searchParams;
  const next = safeNext(query.next);
  const { google } = await signInProviders();
  return (
    <AuthShell
      title="Welcome back."
      intro="Sign in to get to your recordings."
      art={{ doodle: "reading" }}
      note="Everything you recorded is where you left it."
      google={google ? { next } : undefined}
      footer={
        <>
          New to Zeno? <FooterLink href="/register">Create an account</FooterLink>
          <br />
          <FooterLink href="/forgot-password">Forgot your password?</FooterLink>
        </>
      }
    >
      <LoginForm next={next} arrival={arrivalOf(query.arrival)} refusal={googleRefusal(query.error)} />
    </AuthShell>
  );
}
