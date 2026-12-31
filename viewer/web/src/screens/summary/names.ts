/** The deepest folder, with its slash, that leaves a name to each of the names, or nothing. */
export function sharedFolder(names: string[]) {
  const [first = ""] = names;
  let shared = "";
  // A slash in front belongs to the name.
  for (
    let end = first.indexOf("/", 1) + 1;
    end > 0;
    end = first.indexOf("/", end) + 1
  ) {
    const folder = first.slice(0, end);
    if (
      !names.every(
        (name) => name.startsWith(folder) && name.length > folder.length,
      )
    )
      break;
    shared = folder;
  }
  return shared;
}
