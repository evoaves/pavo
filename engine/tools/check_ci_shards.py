#!/usr/bin/env python3
"""Kiểm job `engine-gpu` trong ci.yml: trên mỗi hệ điều hành, không phần test nào bị bỏ sót hay chạy hai lần.

Bước test trong ci.yml đã kiểm các phần test lib hợp lại đúng bằng toàn bộ test lib. Nó không thấy được một phần không có
job nào trong ma trận chạy; script này kiểm chỗ đó: mỗi hệ điều hành có đúng một job chạy test tích hợp, và mỗi phần được kê
trong vòng `for p in ...` có đúng một job.
"""
import re
import sys
from collections import Counter
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "ci.yml"
SYSTEMS = ("ubuntu-latest", "windows-latest")


def check_text(text):
    """Danh sách lỗi của nội dung ci.yml; rỗng là đạt."""
    job = re.search(r"^  engine-gpu:\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S)
    if not job:
        return ["không thấy job engine-gpu"]
    job = job.group(1)
    loop = re.search(r"^\s*for p in ([^;\n]+); do list ", job, re.M)
    matrix = re.search(r"^        include:\n(.*?)(?=^    \S)", job, re.M | re.S)
    if not loop or not matrix:
        return ["không thấy ma trận hoặc vòng `for p in ...` của job engine-gpu"]
    parts = loop.group(1).split()
    rows = [
        dict(re.findall(r"^\s+(?:- )?(\w+): (.+?)\s*$", row, re.M))
        for row in re.split(r"^(?=          - )", matrix.group(1), flags=re.M)
        if re.search(r"^          - ", row, re.M)
    ]
    errors = []
    for system in sorted({row.get("os", "?") for row in rows} | set(SYSTEMS)):
        own = [row for row in rows if row.get("os") == system]
        integration = sum(row.get("integration") == "true" for row in own)
        if integration != 1:
            errors.append(f"{system}: {integration} job chạy test tích hợp, cần đúng 1")
        jobs = Counter(row.get("lib_part") for row in own)
        jobs.pop("none", None)
        # `all` chạy trọn test lib một mình, thay cho mọi phần.
        if jobs != Counter(["all"]) and jobs != Counter(parts):
            errors.append(f"{system}: phần test lib của các job là {dict(jobs)}, cần mỗi phần {parts} đúng một job")
    return errors


def main():
    errors = check_text(WORKFLOW.read_text(encoding="utf-8"))
    for error in errors:
        print(f"{WORKFLOW.name}: {error}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
