// Checkpoint C4: devices and tags survive a restart (AC-54, AC-60).
//
// Phase "create" builds two devices through the real UI. Phase "restart" starts
// the app again on the same data directory and checks that everything is there.

const TEXT = {
  zh: {
    devices: "设备", newDevice: "新建设备", save: "保存", addTag: "添加标签",
    name: "设备名称", model: "设备型号", software: "软件版本",
    createTag: (n) => `新建标签“${n}”`, tagsTab: "标签",
  },
  en: {
    devices: "Devices", newDevice: "New device", save: "Save", addTag: "Add tag",
    name: "Name", model: "Model", software: "Software",
    createTag: (n) => `Create tag "${n}"`, tagsTab: "Tags",
  },
};

function checker() {
  const failures = [];
  const check = (ok, what) => {
    console.log(`${ok ? "PASS" : "FAIL"} ${what}`);
    if (!ok) failures.push(what);
  };
  return { check, failures };
}

async function create(page, ctx) {
  const t = TEXT[ctx.language];
  const { check, failures } = checker();

  check(await page.hasButton(t.devices), "the Devices button is on the first screen");
  check(
    await page.js(`!!document.querySelector(".xterm")`),
    "the terminal is mounted under the button",
  );
  await page.shot(`${ctx.out}/1-first-screen.png`);

  await page.click(t.devices);
  await page.click(t.newDevice);

  // Device 1: name only (AC-60).
  await page.waitFor(`!!${page.inputByLabel(t.name)}`, "the name field");
  await page.type(page.inputByLabel(t.name), "Thor A");
  await page.click(t.save);
  await page.waitFor(`document.body.innerText.includes("Thor A")`, "Thor A in the list");
  check(
    !(await page.js(`!!${page.inputByLabel(t.name)}`)),
    "the form closes after saving a device that has only a name",
  );

  // Device 2: model, software version and two tags created on the spot.
  await page.click(t.newDevice);
  await page.waitFor(`!!${page.inputByLabel(t.name)}`, "the name field again");
  await page.type(page.inputByLabel(t.name), "Orin B");
  await page.type(page.inputByLabel(t.model), "N60");
  await page.type(page.inputByLabel(t.software), "JetPack 7.1");
  for (const tag of ["ACME", "Globex"]) {
    await page.click(t.addTag, false);
    await page.waitFor(`!!document.querySelector('input[type=search]')`, "the tag search box");
    await page.type(`document.querySelector('input[type=search]')`, tag);
    await page.click(t.createTag(tag));
    await page.waitFor(
      `!document.querySelector('input[type=search]')`,
      `the picker to close after creating ${tag}`,
    );
  }
  await page.shot(`${ctx.out}/2-form-with-tags.png`);
  await page.click(t.save);
  await page.waitFor(`document.body.innerText.includes("Orin B")`, "Orin B in the list");

  const body = await page.text();
  check(body.includes("Thor A"), "Thor A is listed");
  check(
    body.includes("Orin B") && body.includes("N60") && body.includes("JetPack 7.1"),
    "Orin B is listed with its model and software version",
  );
  check(body.includes("ACME") && body.includes("Globex"), "Orin B shows both tag pills");
  await page.shot(`${ctx.out}/3-device-list.png`);
  return failures;
}

async function restart(page, ctx) {
  const t = TEXT[ctx.language];
  const { check, failures } = checker();

  await page.click(t.devices);
  await page.waitFor(
    `document.body.innerText.includes("Thor A")`,
    "the devices to load after the restart",
    20000,
  );
  const body = await page.text();
  check(body.includes("Thor A"), "after the restart: Thor A is still there");
  check(
    body.includes("Orin B") && body.includes("N60") && body.includes("JetPack 7.1"),
    "after the restart: Orin B keeps its model and software version",
  );
  check(
    body.includes("ACME") && body.includes("Globex"),
    "after the restart: both tags are still on Orin B",
  );
  await page.shot(`${ctx.out}/4-after-restart-devices.png`);

  await page.click(t.tagsTab);
  await page.waitFor(`document.body.innerText.includes("ACME")`, "the tag library");
  const tags = await page.text();
  check(
    tags.includes("ACME") && tags.includes("Globex"),
    "after the restart: the tag library lists both tags",
  );
  await page.shot(`${ctx.out}/5-after-restart-tags.png`);
  return failures;
}

export const phases = [
  { name: "create two devices and two tags", run: create },
  { name: "restart the app and look again", run: restart },
];
