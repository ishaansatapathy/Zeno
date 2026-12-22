import type { Metadata } from "next";

import { Page } from "@/components/app/ui";
import { RecordingPage } from "@/components/recording/RecordingPage";

export const metadata: Metadata = { title: "Recording | Zeno" };

export default async function Recording({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  return (
    <Page>
      <RecordingPage id={id} />
    </Page>
  );
}
