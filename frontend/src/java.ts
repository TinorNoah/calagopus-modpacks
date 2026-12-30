// Image labels are hints, so conflicting or ambiguous versions require manual selection.
function major(value: string) {
  const versions = new Set(
    [...value.matchAll(/(?:^|[^a-z0-9])(?:openjdk|java|jdk|jre|temurin)[ _:-]*(\d+)(?=$|[^0-9])/gi)].map((m) =>
      Number(m[1]),
    ),
  );
  return versions.size > 1 ? -1 : [...versions][0];
}

export function javaImage(images: Record<string, string>, current: string, required: number) {
  const candidates = Object.entries(images)
    .filter(([name, image]) => {
      const label = major(name);
      const tag = major(image.split('@')[0].split('/').pop()!);
      return (
        (label === required || tag === required) &&
        (label === undefined || label === required) &&
        (tag === undefined || tag === required)
      );
    })
    .map(([, image]) => image);
  if (candidates.includes(current)) return current;
  if (!Object.values(images).includes(current) && major(current.split('@')[0].split('/').pop()!) === required)
    return current;
  return candidates[0];
}
