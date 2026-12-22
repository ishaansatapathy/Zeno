import type { Metadata } from "next";

import { Page, PageHead } from "@/components/app/ui";
import { Library } from "@/components/library/Library";

export const metadata: Metadata = { title: "Library | Zeno" };

export default function LibraryPage() {
  return (
    <Page>
      <PageHead title="Your library" intro="Everything you record, stream and meet ends up here, with a link ready to send." />
      <Library />
    </Page>
  );
}
