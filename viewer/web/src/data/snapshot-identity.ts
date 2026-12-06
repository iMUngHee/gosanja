export type MemberDigest = [name: string, digest: number[]];

export async function snapshotMemberDigest(
  name: string,
  bytes: Uint8Array,
): Promise<MemberDigest> {
  const view =
    bytes.buffer instanceof ArrayBuffer
      ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength)
      : Uint8Array.from(bytes);
  return [
    name,
    [...new Uint8Array(await crypto.subtle.digest("SHA-256", view))],
  ];
}

export async function snapshotIdentity(
  members: MemberDigest[],
): Promise<string | undefined> {
  if (!members.length) return undefined;
  const bytes = new TextEncoder().encode(JSON.stringify(members.sort()));
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(digest, (byte) => byte.toString(16).padStart(2, "0")).join(
    "",
  );
}
