"""Recheck version-specific public packages and the retained Cargo install.

Only the reviewed controller can select hosts, archive names and exact hashes.
None of the acquisition inputs are executable during this step.
"""
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import tarfile
import time
import zipfile

from distribution import TARGETS as PREBUILT, archive_files, bundle_name
from qleisli_dependency import require, unique_object
from registry_handoff import TARGETS, check_handoff, payload_identities
from release_version import RegistryVersions
from verify_publication import SIGNED_RELEASES, linked_support_version, tagged_release, verify_downloads
from verify_release import TOOLS

REPO = "MGYamada/qlirgo"
WORKFLOW = ".github/workflows/release-verify.yml"
VERSION = "0.3.4"
LIMIT = 128 << 20
REPORT = "qlirgo-published-registry.json"
TAR = "qlirgo-published-registry.tar"
RELEASES = "https://api.github.com/repos/" + REPO + "/releases/"
ORIGIN = "https://github.com/" + REPO + "/releases/"
VERSIONS = RegistryVersions(VERSION, VERSION)
V035 = RegistryVersions("0.3.5", "0.3.5")
V036 = RegistryVersions("0.3.6", "0.3.6")
DEFAULTS = {V035: (490308360, "v0.3.4"), V036: (499974892, "v0.3.5")}


def layout(versions):
    require(versions in (VERSIONS, V035, V036), "Unsupported published pair")
    label = "v" + versions.qlirgo
    names = {"install.sh", "SHA256SUMS", *(bundle_name(t, versions.qlirgo) + ".tar.gz" for t in PREBUILT)}
    return label, RELEASES + "tags/" + label, ORIGIN + "download/" + label + "/", names


TAG, API, DOWNLOAD, NAMES = layout(VERSIONS)


def decode(data):
    result = json.loads(data.decode("utf-8"), object_pairs_hook=unique_object)
    require(type(result) is dict, "Expected a JSON object")
    return result


def identity(data):
    return {"bytes": len(data), "sha256": "sha256:" + hashlib.sha256(data).hexdigest()}


def ensure_identity(entry, maximum=LIMIT):
    require(type(entry) is dict and set(entry) == {"bytes", "sha256"} and type(entry["bytes"]) is int
            and 0 < entry["bytes"] <= maximum and re.fullmatch("sha256:[0-9a-f]{64}", entry["sha256"]),
            "Incorrect length or digest")


def compare(raw, entry):
    ensure_identity(entry)
    require(identity(raw) == entry, "Downloaded bytes differ from the review")


def save(path, data, executable=False):
    with path.open("xb") as out:
        out.write(data)
    path.chmod(0o700 if executable else 0o600)


def archive_identity(data):
    return dict(sha256=hashlib.sha256(data).hexdigest(), size=len(data))


def tag(root, approval, *, versions=None):
    # The plan supplies a tag object. Never infer the product from the
    # controller's Cargo.toml or allow a plan to cross workflow versions.
    selected = next((pair for pair in (VERSIONS, V035, V036)
                     if SIGNED_RELEASES[pair.qlirgo] == approval["tag_object"]), None)
    require(selected is not None and versions in (None, selected), "Wrong signed companion version")
    versions = selected
    label = layout(versions)[0]
    commit, manifest = tagged_release(root, versions.qlirgo)
    obj = subprocess.check_output(
        ["git", "--no-replace-objects", "rev-parse", "--verify", "refs/tags/" + label], cwd=root, text=True).strip()
    require(commit == approval["commit"] and approval["tag_object"] == obj
            and linked_support_version(manifest) == versions.support, "Wrong signed companion tag or support pin")
    return {name: subprocess.check_output(["git", "--no-replace-objects", "show", commit + ":" + name],
                                          cwd=root) for name in ("LICENSE", "NOTICE", "install.sh")}


def public_read(operation, *args, **kwargs):
    """Repeat one interrupted anonymous read before any package can be installed."""
    try:
        return operation(*args, **kwargs)
    except subprocess.CalledProcessError as exc:
        prefix = ["/usr/bin/curl", "--disable", "--no-netrc", "--silent", "--fail"]
        if exc.returncode != 56 or not isinstance(exc.cmd, list) or exc.cmd[:5] != prefix:
            raise
        print("Interrupted public download. Retrying the same selection once.", flush=True)
        time.sleep(2)
    return operation(*args, **kwargs)


def anonymous(url, limit, *, versions=VERSIONS):
    _, api, download, names = layout(versions)
    allowed = {api, *(download + name for name in names)}
    if versions in DEFAULTS:
        allowed.add(RELEASES + "latest")
    require(url in allowed and 0 < limit <= LIMIT,
            "Unexpected anonymous release request")
    request = [
        "/usr/bin/curl", "--disable", "--no-netrc", "--silent", "--fail", "--location",
        "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "4", "--connect-timeout", "20",
        "--max-time", "270", "--max-filesize", str(limit), "--user-agent", f"qlirgo-{versions.qlirgo}-verification", url]
    options = dict(env={"LC_ALL": "C"}, timeout=280)
    # Preserve historical read handling without opting v0.3.6 into any retry policy.
    if versions == V036:
        raw = subprocess.check_output(request, **options)
    else:
        raw = public_read(subprocess.check_output, request, **options)
    require(0 < len(raw) <= limit, "Bad public download length")
    return raw


def release(root, directory, approval, *, versions=VERSIONS):
    documents = tag(root, approval, versions=versions)
    label, api, download, names = layout(versions)
    if versions in DEFAULTS:
        previous, label_before = DEFAULTS[versions]
        latest = decode(anonymous(RELEASES + "latest", 2 << 20, versions=versions))
        require(latest["id"] == previous and latest["tag_name"] == label_before
                and latest["html_url"] == ORIGIN + "tag/" + label_before
                and latest["draft"] is latest["prerelease"] is False
                and (versions != V036 or latest.get("immutable") is True), "Different qlirgo default")
    metadata = decode(anonymous(api, 2 << 20, versions=versions))
    expected = approval["assets"]
    require(set(expected) == names and type(approval["id"]) is int and approval["id"] > 0
            and type(metadata["id"]) is int and metadata["id"] == approval["id"]
            and metadata["immutable"] is True and metadata["tag_name"] == label
            and metadata["draft"] is metadata["prerelease"] is False
            and len(metadata["assets"]) == len(names)
            and {item["name"] for item in metadata["assets"]} == names, "Wrong qlirgo release")
    directory.mkdir(mode=0o700)
    for asset in metadata["assets"]:
        name = asset["name"]
        item = expected[name]
        require(type(item["id"]) is int and item["id"] > 0 and item["id"] == asset["id"]
                and asset["browser_download_url"] == download + name, "Wrong companion asset")
        selected = {k: item[k] for k in ("bytes", "sha256")}
        ensure_identity(selected)
        raw = anonymous(download + name, selected["bytes"], versions=versions)
        compare(raw, selected)
        save(directory / name, raw)
    verify_downloads(versions.qlirgo, metadata, directory, expected["SHA256SUMS"]["sha256"][7:])
    sums = "".join(expected[n]["sha256"][7:] + "  " + n + "\n" for n in sorted(names - {"SHA256SUMS"}))
    require((directory / "SHA256SUMS").read_bytes() == sums.encode()
            and (directory / "install.sh").read_bytes() == documents["install.sh"],
            "Wrong checksums or installer")
    return dict(release_id=metadata["id"], tag_object=approval["tag_object"], commit=approval["commit"],
                tag=label, assets=expected, anonymous=True), documents


def producer(meta, artifact, selection, target):
    run, attempt = selection["run"], selection["attempt"]
    require(target in TARGETS and type(run) is type(attempt) is int and run > 0 and attempt > 0
            and re.fullmatch("[a-f0-9]{40}", selection["head"])
            and meta["id"] == run and meta["run_attempt"] == attempt
            and meta["head_sha"] == selection["head"] and meta["head_branch"] == "main"
            and meta["path"] == WORKFLOW and meta["event"] == "workflow_dispatch"
            and meta["actor"]["id"] == meta["triggering_actor"]["id"] == 26708589
            and meta["repository"]["id"] == meta["head_repository"]["id"] == 1395987276
            and meta["status"] == "completed" and meta["conclusion"] == "success", "Different registry run")
    ensure_identity(selection["zip"])
    require(artifact["expired"] is False and artifact["id"] == selection["id"]
            and artifact["workflow_run"]["id"] == run and artifact["workflow_run"]["head_sha"] == meta["head_sha"]
            and artifact["name"] == "qlirgo-published-registry-" + target
            and artifact["digest"] == selection["zip"]["sha256"]
            and artifact["size_in_bytes"] == selection["zip"]["bytes"], "Different registry artifact")


def retained(payload, selection):
    compare(payload, selection["zip"])
    with zipfile.ZipFile(io.BytesIO(payload)) as archive:
        require(len(archive.infolist()) == 2 and set(archive.namelist()) == {REPORT, TAR},
                "Wrong registry handoff inventory")
        for item in archive.infolist():
            require(not item.flag_bits & 1 and (item.external_attr >> 16) & 0o170000 in (0, 0o100000)
                    and 0 < item.file_size <= (LIMIT if item.filename == TAR else 1 << 20),
                    "Invalid registry handoff member")
        data, raw = archive.read(TAR), archive.read(REPORT)
    compare(data, selection["handoff"])
    compare(raw, selection["report"])
    return data, decode(raw)


def registry(path, selection, report, target, pins, versions=VERSIONS):
    expected_producer = dict(workflow_ref=REPO + "/" + WORKFLOW + "@refs/heads/main",
                             workflow_sha=selection["head"], run_id=selection["run"], attempt=selection["attempt"])
    raw = path.read_bytes()
    compare(raw, selection["handoff"])
    digest = archive_identity(raw)
    record = check_handoff(path, digest["sha256"], target, versions)
    require(record["producer"] == expected_producer and report == dict(record, handoff=digest)
            and record["qlirgo_commit"] == pins["commit"]
            and record["rustc"].splitlines()[0] == "rustc 1.85.0 (4d91de4e4 2025-02-17)"
            and "host: " + target in record["rustc"].splitlines(), "Different registry verifier, compiler or source")
    expected = payload_identities(record, target, versions)
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as archive:
        files = {name: archive.extractfile(name).read() for name in expected}
    support = files.pop("qleisli-tooling-" + versions.support + ".crate")
    companion = files.pop("qlirgo-" + versions.qlirgo + ".crate")
    compare(companion, pins["companion"])
    compare(support, pins["support"])
    files.update({name: data.encode() for name, data in record["cargo_tracking"].items()})
    return support, companion, files


def materialize(work, files, payload, support, route, *, versions=VERSIONS):
    extras = {".crates2.json", ".crates.toml"} if route == "crates_io" else {"LICENSE", "NOTICE"}
    require(route in ("crates_io", "prebuilt") and set(files) == extras | {"bin/" + name for name in TOOLS},
            "Unexpected installation contents")
    root = work / "pair-source"
    root.mkdir(mode=0o700)
    (root / "bin").mkdir(mode=0o700)
    for name, raw in files.items():
        save(root / name, raw, name.startswith("bin/"))
    save(work / "companion.archive", payload)
    save(work / ("qleisli-tooling-" + versions.support + ".crate"), support)
    return dict(files={k: identity(v) for k, v in files.items()},
                executables={n: identity(files["bin/" + n]) for n in TOOLS},
                companion_asset=identity(payload), support_crate=identity(support))


def prepare(root, work, plan, target, selected, *, versions=VERSIONS):
    approval, route = plan["peer"], plan["route"]
    public = work / "companion-public"
    observed, documents = release(root, public, approval, versions=versions)
    retained_dir = work / "retained"
    report = decode((retained_dir / REPORT).read_bytes())
    support, companion, files = registry(retained_dir / TAR, selected, report, target, approval, versions)
    if route == "prebuilt":
        host = "x86_64-unknown-linux-musl" if target == "x86_64-unknown-linux-gnu" else target
        archive = public / (bundle_name(host, versions.qlirgo) + ".tar.gz")
        files = archive_files(root, archive, host, versions.qlirgo, documents=documents)
        companion = archive.read_bytes()
    return materialize(work, files, companion, support, route, versions=versions), observed
