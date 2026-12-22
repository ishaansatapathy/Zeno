import type { ChoiceOption } from "@/components/forms/controls";

/** The youngest a person may be to hold an account. The API enforces the same number (`MINIMUM_AGE_YEARS`). */
export const MINIMUM_AGE = 18;

export type SignupRole = "creator" | "student";

/** Who a new account is for. Asked the same way whether it is made with a password or with Google. */
export const ROLES: readonly ChoiceOption<SignupRole>[] = [
  { value: "creator", title: "Record and share", line: "Make recordings, go live, share links, sell courses." },
  { value: "student", title: "Watch and learn", line: "Follow what teachers and teams share with you." },
];

export const AGE_PROBLEM = `You must be at least ${MINIMUM_AGE} years old to make an account.`;
