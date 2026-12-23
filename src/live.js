(async () => {
  let have = 0;
  for (;;) {
    try {
      const now = Number(await (await fetch(`/_inkpress/after/${have}`)).text());
      if (have && now !== have) return location.reload();
      have = now;
    } catch {
      await new Promise((r) => setTimeout(r, 1000));
    }
  }
})();
