import { Chores } from "@/components/landing/Chores";
import { Closing } from "@/components/landing/Closing";
import { Comments } from "@/components/landing/Comments";
import { Edit } from "@/components/landing/Edit";
import { Faq } from "@/components/landing/Faq";
import { Hero } from "@/components/landing/Hero";
import { HowItWorks } from "@/components/landing/HowItWorks";
import { Library } from "@/components/landing/Library";
import { Live } from "@/components/landing/Live";
import { Measured } from "@/components/landing/Measured";
import { Motion } from "@/components/motion/Motion";
import { WhoFor } from "@/components/landing/WhoFor";
import { Footer } from "@/components/site/Footer";
import { Header } from "@/components/site/Header";

/**
 * The landing page, in the order a visitor's questions come: what it is (hero), why it matters
 * (the chores it removes), how it works, going live, editing what you made, who it is for, what
 * happens after you send it (comments), where everything ends up (the library: the studio,
 * meetings, courses), what we can prove (measured), the rest (questions), and go.
 */
export default function Home() {
  return (
    <>
      <Header />
      <main id="main">
        <Hero />
        <Chores />
        <HowItWorks />
        <Live />
        <Edit />
        <WhoFor />
        <Comments />
        <Library />
        <Measured />
        <Faq />
        <Closing />
      </main>
      <Footer />
      <Motion />
    </>
  );
}
