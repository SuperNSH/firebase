export const VECTORS = {
  "urls": [
    {
      "url": "gs://demo-nsh.firebasestorage.app/a/b.txt",
      "bucket": "demo-nsh.firebasestorage.app",
      "path": "a/b.txt"
    },
    {
      "url": "gs://other/a//b/",
      "bucket": "other",
      "path": "a/b"
    },
    {
      "url": "gs://other/a%20b",
      "bucket": "other",
      "path": "a%20b"
    },
    {
      "url": "GS://other",
      "bucket": "other",
      "path": ""
    },
    {
      "url": "http://127.0.0.1:19199/v0/b/demo-nsh.firebasestorage.app/o/a%2Fb%20c.txt?alt=media&token=t",
      "bucket": "demo-nsh.firebasestorage.app",
      "path": "a/b c.txt"
    },
    {
      "url": "https://firebasestorage.googleapis.com/v0/b/other/o/a%2Fb.txt",
      "bucket": "other",
      "path": "a/b.txt"
    },
    {
      "url": "https://firebasestorage.googleapis.com/v0/b/other/o",
      "bucket": "other",
      "path": ""
    },
    {
      "url": "https://storage.googleapis.com/other/a/b.txt",
      "bucket": "other",
      "path": "a/b.txt"
    },
    {
      "url": "https://storage.cloud.google.com/other/a/b.txt#top",
      "bucket": "other",
      "path": "a/b.txt"
    },
    {
      "url": "https://example.com/v0/b/other/o/a",
      "code": "storage/invalid-url"
    },
    {
      "url": "https://firebasestorage.googleapis.com/v0/b/other/x/a",
      "code": "storage/invalid-url"
    },
    {
      "url": "https://firebasestorage.googleapis.com/v0/b/other/o/%E0%A4%A",
      "code": "storage/invalid-url"
    },
    {
      "url": "gs://",
      "code": "storage/invalid-url"
    },
    {
      "url": "a/b.txt",
      "code": "storage/invalid-url"
    }
  ],
  "refs": [
    {
      "path": "a/b.txt",
      "child": "c",
      "fullPath": "a/b.txt",
      "name": "b.txt",
      "parent": "a",
      "childPath": "a/b.txt/c"
    },
    {
      "path": "/a//b/",
      "child": "//c//d/",
      "fullPath": "a/b",
      "name": "b",
      "parent": "a",
      "childPath": "a/b/c/d"
    },
    {
      "path": "a",
      "child": "",
      "fullPath": "a",
      "name": "a",
      "parent": "",
      "childPath": "a"
    },
    {
      "path": "",
      "child": "c",
      "fullPath": "",
      "name": "",
      "parent": null,
      "childPath": "c"
    }
  ],
  "strings": [
    {
      "format": "raw",
      "text": "héllo",
      "decoded": "héllo"
    },
    {
      "format": "base64",
      "text": "aGk/Pj4=",
      "decoded": "hi?>>"
    },
    {
      "format": "base64",
      "text": "aGk",
      "decoded": "hi"
    },
    {
      "format": "base64url",
      "text": "aGk_Pj4",
      "decoded": "hi?>>"
    },
    {
      "format": "data_url",
      "text": "data:text/css;base64,aGk=",
      "decoded": "hi",
      "contentType": "text/css"
    },
    {
      "format": "data_url",
      "text": "data:,a%20b%2C",
      "decoded": "a b,"
    },
    {
      "format": "data_url",
      "text": "data:text/plain;charset=utf-8,hi",
      "decoded": "hi",
      "contentType": "text/plain;charset=utf-8"
    },
    {
      "format": "base64",
      "text": "aGk_",
      "code": "storage/invalid-argument"
    },
    {
      "format": "base64",
      "text": "aGkaa",
      "code": "storage/invalid-argument"
    },
    {
      "format": "base64url",
      "text": "aGk/",
      "code": "storage/invalid-argument"
    },
    {
      "format": "data_url",
      "text": "text/css,hi",
      "code": "storage/invalid-argument"
    },
    {
      "format": "data_url",
      "text": "data:,%zz",
      "code": "storage/invalid-argument"
    }
  ],
  "statuses": [
    {
      "status": 400,
      "body": "{\"error\":{\"message\":\"Provided MD5 hash does not match\"}}",
      "code": "storage/invalid-checksum"
    },
    {
      "status": 400,
      "body": "",
      "code": "storage/unknown"
    },
    {
      "status": 401,
      "body": "",
      "code": "storage/unauthenticated"
    },
    {
      "status": 401,
      "body": "{\"error\":{\"message\":\"Firebase App Check token is invalid.\"}}",
      "code": "storage/unauthorized-app"
    },
    {
      "status": 402,
      "body": "",
      "code": "storage/quota-exceeded"
    },
    {
      "status": 403,
      "body": "{\"error\":{\"message\":\"Permission denied.\"}}",
      "code": "storage/unauthorized"
    },
    {
      "status": 404,
      "body": "Not Found",
      "code": "storage/object-not-found"
    },
    {
      "status": 404,
      "body": "{\"error\":{\"message\":\"The specified bucket does not exist.\"}}",
      "code": "storage/bucket-not-found"
    },
    {
      "status": 404,
      "body": "{\"error\":{\"message\":\"The project was not found.\"}}",
      "code": "storage/project-not-found"
    },
    {
      "status": 409,
      "body": "",
      "code": "storage/invalid-checksum"
    },
    {
      "status": 418,
      "body": "not json",
      "code": "storage/unknown"
    }
  ],
  "lists": [
    {
      "page": {
        "prefixes": [
          "a/b/",
          null,
          7
        ],
        "items": [
          null,
          {
            "name": "a/c.txt"
          },
          {},
          "x",
          {
            "name": null
          }
        ],
        "nextPageToken": "t"
      },
      "prefixes": [
        "a/b/"
      ],
      "items": [
        "a/c.txt"
      ],
      "nextPageToken": "t"
    },
    {
      "page": null,
      "prefixes": [],
      "items": [],
      "nextPageToken": null
    },
    {
      "page": {
        "items": {}
      },
      "prefixes": [],
      "items": [],
      "nextPageToken": null
    }
  ]
};
