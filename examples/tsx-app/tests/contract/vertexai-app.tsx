import { mount, signal, Text } from "nsh";
import { AIErrorCode } from "nsh-firebase/ai";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getGenerativeModel, getVertexAI, VertexAIErrorCode } from "nsh-firebase/vertexai";

const line = signal("running");
mount(() => <Text testID="contract">{line()}</Text>);

const ai = getVertexAI(initializeApp(demoOptions()));

getGenerativeModel(ai, { model: "gemini-x" })
  .generateContent("hi")
  .then(
    () => "answered",
    (error) => error.code,
  )
  .then((code) => line.set(JSON.stringify({ code, location: ai.location, sameCodes: VertexAIErrorCode === AIErrorCode })));
